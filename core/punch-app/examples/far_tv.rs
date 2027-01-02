//! Looks for TVs through a paired device, for the test of the app on a TV. It
//! uses the devices in `PUNCH_HOME`. Not part of any release.
//!
//! ```text
//! far_tv <server>
//! ```

use anyhow::Context;
use punch_app::*;
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let server = std::env::args().nth(1).context("which server?")?;
    let home = std::env::var_os("PUNCH_HOME").context("set PUNCH_HOME to a folder for tests")?;
    let settings = serde_json::json!({ "server": server }).to_string();
    std::fs::write(std::path::Path::new(&home).join("app.json"), settings)?;
    let app = App::new(Options {
        downloads: std::env::temp_dir(),
        ..Options::default()
    })?;
    tokio::time::timeout(Duration::from_secs(90), look(&app)).await?
}

async fn look(app: &App) -> anyhow::Result<()> {
    for device in app.list_devices().await? {
        match app.tv_helper(&device.id).await {
            Ok(mut helper) => {
                for tv in helper.find().await? {
                    println!("found {:?} ({:?}) through {}", tv.name, tv.id, device.name);
                    let far = helper.connect(&tv.id).await;
                    println!("connected: {}", far.is_ok());
                }
            }
            Err(error) => println!("no help from {}: {error}", device.name),
        }
    }
    println!("looked");
    Ok(())
}
