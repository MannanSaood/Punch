//! A computer with a clipboard, for the test of the Android app: the `punch`
//! command has none. It uses the devices in `PUNCH_HOME`, and says yes to
//! everything. Not part of any release.
//!
//! ```text
//! clipboard <server> send <name of a device> <text, or @file>
//! clipboard <server> take
//! ```

use anyhow::Context;
use punch_app::*;
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let home = std::env::var_os("PUNCH_HOME").context("set PUNCH_HOME to a folder for tests")?;
    let (server, work) = args.split_first().context("which server?")?;
    let settings = serde_json::json!({ "server": server });
    std::fs::write(
        std::path::Path::new(&home).join("app.json"),
        settings.to_string(),
    )?;
    let app = App::new(Options {
        downloads: std::env::temp_dir(),
        clipboard: Some(Arc::new(|text, _| {
            println!("took {text:?}");
            Ok(())
        })),
        ..Options::default()
    })?;
    let limit = Duration::from_secs(120);
    tokio::time::timeout(limit, run(&app, work)).await?
}

async fn run(app: &App, work: &[&str]) -> anyhow::Result<()> {
    let mut events = app.subscribe();
    let sent = match work {
        ["send", device, text] => {
            let text = match text.strip_prefix('@') {
                Some(file) => std::fs::read_to_string(file)?,
                None => text.to_string(),
            };
            let all = app.list_devices().await?;
            let found = all.iter().find(|it| it.name == *device);
            let id = &found.context("no such device")?.id;
            Some(app.send_clipboard(id, text).await?)
        }
        ["take"] => {
            app.start().await?;
            println!("ready");
            None
        }
        _ => anyhow::bail!("send <device> <text>, or take"),
    };
    loop {
        let now = app.overview();
        for question in now.questions {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let yes = Answer {
                yes: true,
                ..Answer::default()
            };
            app.answer(&question.id, yes)?;
        }
        let mine = |it: &&Session| match &sent {
            Some(id) => it.id == *id,
            None => it.kind == Kind::ReceiveClipboard,
        };
        match now.sessions.iter().find(mine).map(|it| &it.state) {
            Some(State::Done) => return Ok(()),
            Some(it) if it.is_over() => anyhow::bail!("{it:?}"),
            _ => {}
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), events.recv()).await;
    }
}
