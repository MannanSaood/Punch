mod cli;
mod console;
mod doctor;
mod paired;

use clap::{Parser, Subcommand, ValueEnum};
use punch_core::devices;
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

    /// Send files or whole folders to a peer
    Send {
        /// The files and folders to send, together
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
        /// Send to this paired device, without a code
        #[arg(long, conflicts_with = "uses")]
        to: Option<String>,
        /// How many receivers can fetch the file with this code
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        uses: u32,
    },

    /// Receive files from a peer
    Receive {
        /// The connection code from the sender
        code: String,
        /// Destination directory (default: current directory)
        #[arg(long, short, default_value = ".")]
        dest: String,
        /// If there is a file or folder of the same name already, keep both
        #[arg(long)]
        keep_both: bool,
    },

    /// Get to know another device, so that no codes are needed any more
    Pair {
        /// The code shown on the other device. Without it, one is made here
        code: Option<String>,
    },

    /// See the paired devices, and choose what each may do here
    Devices {
        #[command(subcommand)]
        action: Option<DevicesAction>,
    },

    /// Let paired devices reach this one while this runs
    Listen {
        /// Share a port of this device with one paired device: <port>=<device>
        #[arg(long)]
        share: Vec<paired::ShareArgument>,
        /// Share those ports for UDP as well
        #[arg(long, requires = "share")]
        udp: bool,
        /// Where accepted files are saved (default: current directory)
        #[arg(long, short, default_value = ".")]
        dest: std::path::PathBuf,
    },

    /// Chat with a paired device
    Chat {
        /// The name of the device
        device: String,
    },

    /// Open a terminal on a paired computer
    Shell {
        /// The name of the computer
        device: String,
    },

    /// End every terminal that paired devices have open on this computer
    Stop,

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
    /// Use a port that a paired device shares with this one
    Use {
        /// The name of the device
        device: String,
        /// Its port
        port: u16,
        /// Local port to listen on (auto-assigned if omitted)
        #[arg(long, short)]
        local: Option<u16>,
    },
}

#[derive(Subcommand)]
enum DevicesAction {
    /// Ask a paired device what this one may do there
    Show { device: String },
    /// Make a paired phone ring, to find it
    Ring { device: String },
    /// Allow a paired device to do something here
    Allow {
        device: String,
        #[arg(required = true, value_enum)]
        permissions: Vec<Permission>,
    },
    /// Take a permission away, and end what uses it
    Deny {
        device: String,
        #[arg(required = true, value_enum)]
        permissions: Vec<Permission>,
    },
    /// Call a paired device something else, only on this one
    Rename { device: String, name: String },
    /// Forget a device and end everything it is doing here
    Remove { device: String },
    /// Let a device open terminals here without asking, for a limited time
    #[command(group = clap::ArgGroup::new("time").required(true))]
    Unattended {
        device: String,
        /// For how long
        #[arg(long, group = "time", value_parser = clap::value_parser!(u32).range(1..=720))]
        hours: Option<u32>,
        /// Ask about every terminal again
        #[arg(long, group = "time")]
        off: bool,
    },
    /// Whether paired devices can ask for a terminal on this computer at all
    Terminals {
        #[arg(value_enum)]
        state: Switch,
        /// End a terminal when nothing was typed for this long
        #[arg(long)]
        idle_minutes: Option<u32>,
        /// End every terminal after this long
        #[arg(long)]
        max_minutes: Option<u32>,
    },
    /// Choose what this device calls itself when pairing
    Name { name: String },
    /// Show which devices had a terminal here
    History,
    /// Forget all devices and start again
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Permission {
    /// Offer files, which are still asked about
    Files,
    /// Use the ports shared with it
    Ports,
    /// Ask for a chat
    Chat,
    /// Ask for a terminal: full control of this account
    Terminal,
    /// Offer text for the clipboard, which is still asked about
    Clipboard,
    /// Make this device ring and see its battery. Only phones can do that
    Find,
    /// Show its notifications here. `punch listen` prints them
    Notifications,
    /// Show its screen on TVs near this device. Only the apps help with that
    Tv,
    /// Ask to see and use this phone. Only phones can do that
    Phone,
    /// Play, pause and change the volume here, without a question
    Media,
    /// Ask for the pointer and the keyboard: full control of this account
    Control,
}

impl From<Permission> for devices::Permission {
    fn from(permission: Permission) -> Self {
        match permission {
            Permission::Files => Self::Files,
            Permission::Ports => Self::Ports,
            Permission::Chat => Self::Chat,
            Permission::Terminal => Self::Terminal,
            Permission::Clipboard => Self::Clipboard,
            Permission::Find => Self::Find,
            Permission::Notifications => Self::Notifications,
            Permission::Tv => Self::Tv,
            Permission::Phone => Self::Phone,
            Permission::Media => Self::Media,
            Permission::Control => Self::Control,
        }
    }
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
    // The main thread of a Windows program has a stack of 1 MiB, which is not
    // enough for everything that a session keeps there.
    let started = std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| start(cli));
    let _ = started.expect("could not start a thread").join();
    std::process::exit(101); // Only after a panic.
}

#[tokio::main]
async fn start(cli: Cli) {
    let result = run(cli).await;
    if let Err(error) = &result {
        eprintln!("Error: {}", punch_core::safety::explain(error));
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
                ForwardAction::Use {
                    device,
                    port,
                    local,
                } => {
                    paired::use_port(cli.server, device, port, local).await?;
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
        Commands::Send { files, uses, to } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            match to {
                Some(device) => paired::send(cli.server, device, files).await?,
                None => cli::send(cli.server, files, uses).await?,
            }
        }
        Commands::Pair { code } => paired::pair(cli.server, code).await?,
        Commands::Devices { action } => manage(cli.server, action).await?,
        Commands::Listen { share, udp, dest } => {
            paired::listen(cli.server, share, udp, dest, cli.log).await?;
        }
        Commands::Chat { device } => paired::chat(cli.server, device, cli.log).await?,
        Commands::Shell { device } => paired::shell(cli.server, device).await?,
        Commands::Stop => paired::stop().await?,
        Commands::Receive {
            code,
            dest,
            keep_both,
        } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            cli::receive(cli.server, code, dest, keep_both).await?;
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

async fn manage(server: String, action: Option<DevicesAction>) -> anyhow::Result<()> {
    let core = |all: Vec<Permission>| all.into_iter().map(Into::into).collect();
    match action {
        None => paired::list(server).await,
        Some(DevicesAction::Show { device }) => paired::show(server, device).await,
        Some(DevicesAction::Ring { device }) => paired::ring(server, device).await,
        Some(DevicesAction::Allow {
            device,
            permissions,
        }) => paired::allow(device, core(permissions)).await,
        Some(DevicesAction::Deny {
            device,
            permissions,
        }) => paired::deny(device, core(permissions)).await,
        Some(DevicesAction::Rename { device, name }) => paired::rename(device, name).await,
        Some(DevicesAction::Remove { device }) => paired::remove(device).await,
        Some(DevicesAction::Unattended { device, hours, .. }) => {
            paired::unattended(device, hours).await
        }
        Some(DevicesAction::Terminals {
            state,
            idle_minutes,
            max_minutes,
        }) => paired::terminals(state == Switch::On, idle_minutes, max_minutes).await,
        Some(DevicesAction::Name { name }) => paired::set_name(name).await,
        Some(DevicesAction::History) => paired::history().await,
        Some(DevicesAction::Reset) => paired::reset().await,
    }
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
            &["punch", "send", "file.txt", "other.txt"],
            &["punch", "receive", "7421-K7M-Q2X"],
            &["punch", "receive", "7421-K7M-Q2X", "--keep-both"],
            &["punch", "doctor"],
            &["punch", "send", "file.txt", "--to", "My phone"],
            &["punch", "pair"],
            &["punch", "pair", "7421-K7M-Q2X"],
            &["punch", "devices"],
            &["punch", "devices", "show", "phone"],
            &["punch", "devices", "allow", "phone", "files", "chat"],
            &["punch", "devices", "deny", "phone", "terminal"],
            &["punch", "devices", "remove", "phone"],
            &["punch", "devices", "unattended", "phone", "--hours", "12"],
            &["punch", "devices", "unattended", "phone", "--off"],
            &["punch", "devices", "terminals", "on", "--max-minutes", "30"],
            &["punch", "devices", "name", "My laptop"],
            &["punch", "devices", "history"],
            &["punch", "devices", "reset"],
            &["punch", "listen"],
            &["punch", "listen", "--share", "3000=phone", "--udp"],
            &["punch", "chat", "phone"],
            &["punch", "forward", "use", "laptop", "3000", "-l", "8080"],
            &["punch", "shell", "laptop"],
            &["punch", "stop"],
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
    fn refuses_what_would_be_ambiguous() {
        let commands: &[&[&str]] = &[
            &["punch", "send", "file.txt", "--to", "phone", "--uses", "2"],
            &["punch", "devices", "allow", "phone"],
            &["punch", "devices", "allow", "phone", "everything"],
            &["punch", "devices", "unattended", "phone"],
            &[
                "punch",
                "devices",
                "unattended",
                "phone",
                "--off",
                "--hours",
                "1",
            ],
            &["punch", "devices", "unattended", "phone", "--hours", "1000"],
            &["punch", "devices", "terminals"],
            &["punch", "listen", "--udp"],
        ];
        for command in commands {
            assert!(Cli::try_parse_from(*command).is_err(), "{command:?}");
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
