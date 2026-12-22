use clap::Parser;
use punch_sidecar::{BoundSidecar, SidecarConfig, DEFAULT_PORT, DEFAULT_SERVER};

#[derive(Debug, Parser)]
#[command(
    name = "punch-sidecar",
    about = "Local HTTP sidecar for Punch",
    version
)]
struct Args {
    /// Local HTTP port to listen on.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// Punch signalling server used by future networking operations.
    #[arg(long, default_value = DEFAULT_SERVER)]
    server: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let sidecar = BoundSidecar::bind(SidecarConfig {
        port: args.port,
        server: args.server,
    })
    .await?;
    let local_address = sidecar.local_address();
    println!("punch-sidecar listening on http://{local_address}");
    println!("native client bearer token: {}", sidecar.api_token());

    sidecar
        .serve(async move {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults_and_custom_values() {
        let defaults = Args::try_parse_from(["punch-sidecar"]).unwrap();
        assert_eq!(defaults.port, DEFAULT_PORT);
        assert_eq!(defaults.server, DEFAULT_SERVER);

        let custom = Args::try_parse_from([
            "punch-sidecar",
            "--port",
            "9000",
            "--server",
            "wss://example.com",
        ])
        .unwrap();
        assert_eq!(custom.port, 9000);
        assert_eq!(custom.server, "wss://example.com");
    }
}
