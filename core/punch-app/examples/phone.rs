//! A computer that sees a phone, or a phone that is seen, for the tests of the
//! apps: nothing else has both without a person. It uses the devices in
//! `PUNCH_HOME`, and says yes to everything. Not part of any release.
//!
//! ```text
//! phone <server> see <name of a device> <file for the pictures>
//! phone <server> be <file with pictures>
//! ```
//!
//! The file has each picture with its length before it, and then what the page
//! gets: 1 for a whole one, the size, and H.264. Or 2, and 20 ms of Opus. `see` reads what to do there from
//! its input: `whole`, or an input as the page sends it.

use anyhow::Context;
use punch_app::*;
use punch_core::devices::phone::{Hand, Picture, Screen, Wish};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let home = std::env::var_os("PUNCH_HOME").context("set PUNCH_HOME to a folder for tests")?;
    let (server, work) = args.split_first().context("which server?")?;
    let relay = std::env::var("PUNCH_RELAY").unwrap_or_default();
    let settings = serde_json::json!({ "server": server, "relay": relay }).to_string();
    std::fs::write(Path::new(&home).join("app.json"), settings)?;
    let screen: Option<Arc<dyn Display>> = match work {
        ["be", film] => Some(Arc::new(Film::read(Path::new(film))?)),
        _ => None,
    };
    let app = App::new(Options {
        downloads: std::env::temp_dir(),
        screen,
        ..Options::default()
    })?;
    let limit = Duration::from_secs(600);
    let run = async {
        match work {
            ["see", device, file] => see(&app, device, file.into()).await,
            ["be", _] => be(&app).await,
            _ => anyhow::bail!("see <device> <file>, or be <file>"),
        }
    };
    tokio::time::timeout(limit, run).await?
}

async fn see(app: &App, device: &str, file: PathBuf) -> anyhow::Result<()> {
    let all = app.list_devices().await?;
    let found = all.iter().find(|it| it.name == *device);
    let id = &found.context("no such device")?.id;
    let file = Arc::new(Mutex::new(std::fs::File::create(file)?));
    let count = Arc::new(AtomicU32::new(0));
    let keep = move |all: &[u8]| {
        let length = u32::try_from(all.len()).unwrap_or_default();
        let mut file = file.lock().unwrap();
        let written = file.write_all(&length.to_be_bytes());
        written.and(file.write_all(all)).unwrap();
    };
    let play = {
        let (keep, count) = (keep.clone(), AtomicU32::new(0));
        move |it: Vec<u8>| {
            keep(&[&[2], it.as_slice()].concat());
            let number = count.fetch_add(1, Ordering::Relaxed) + 1;
            if number % 25 == 1 {
                println!("sound {number}");
            }
        }
    };
    let show = move |it: Picture| {
        keep(&packed(&it));
        let number = count.fetch_add(1, Ordering::Relaxed) + 1;
        let whole = if it.is_whole { ", whole" } else { "" };
        println!("picture {number}: {} x {}{whole}", it.width, it.height);
        async {}
    };
    let mut events = app.subscribe();
    let session = app.open_phone(id, show, play).await?;
    {
        let (app, session) = (app.clone(), session.clone());
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { return };
                let hand = match line.trim() {
                    "whole" => Hand::Whole,
                    input => Hand::Act(serde_json::from_str(input).unwrap()),
                };
                println!("did {line}: {}", app.use_phone(&session, hand).is_ok());
            }
        });
    }
    let mut before = String::new();
    loop {
        let it = app.session(&session)?;
        let now = format!(
            "{:?}, paused {}, touches {}",
            it.state, it.paused, it.touches
        );
        if now != before {
            println!("now {now}");
            before = now;
        }
        if it.state.is_over() {
            println!("over: {:?}", it.end);
            return Ok(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), events.recv()).await;
    }
}

async fn be(app: &App) -> anyhow::Result<()> {
    let mut events = app.subscribe();
    app.start().await?;
    println!("ready");
    loop {
        for question in app.overview().questions {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let yes = Answer {
                yes: true,
                ..Answer::default()
            };
            app.answer(&question.id, yes)?;
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), events.recv()).await;
    }
}

fn packed(it: &Picture) -> Vec<u8> {
    let mut all = vec![it.is_whole.into()];
    all.extend(it.width.to_be_bytes());
    all.extend(it.height.to_be_bytes());
    all.extend(&it.data);
    all
}

#[derive(Clone)]
enum Piece {
    Picture(Picture),
    Sound(Vec<u8>),
}

/// Shows the same pictures again and again, with their sound.
struct Film {
    all: Vec<Piece>,
    /// Counts up, so that an earlier thread ends.
    turn: Arc<AtomicU32>,
}

impl Film {
    fn read(file: &Path) -> anyhow::Result<Self> {
        let data = std::fs::read(file)?;
        let mut rest = data.as_slice();
        let mut all = vec![];
        while let Some((length, more)) = rest.split_first_chunk::<4>() {
            let length = usize::try_from(u32::from_be_bytes(*length))?;
            let (one, more) = more.split_at_checked(length).context("it breaks off")?;
            rest = more;
            if let [2, sound @ ..] = one {
                all.push(Piece::Sound(sound.to_vec()));
                continue;
            }
            let [whole, w1, w2, h1, h2, data @ ..] = one else {
                anyhow::bail!("this is no picture");
            };
            all.push(Piece::Picture(Picture {
                is_whole: *whole == 1,
                width: u16::from_be_bytes([*w1, *w2]),
                height: u16::from_be_bytes([*h1, *h2]),
                data: data.to_vec(),
            }));
        }
        let begins = matches!(all.first(), Some(Piece::Picture(it)) if it.is_whole);
        anyhow::ensure!(begins, "no whole one");
        let turn = Arc::default();
        Ok(Self { all, turn })
    }
}

impl Display for Film {
    fn start(&self, who: &str, screen: Screen) -> anyhow::Result<()> {
        println!("shown to {who}");
        let mine = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let (all, turn) = (self.all.clone(), Arc::clone(&self.turn));
        std::thread::spawn(move || {
            for piece in all.iter().cycle() {
                if turn.load(Ordering::SeqCst) != mine {
                    return;
                }
                let sent = match piece.clone() {
                    Piece::Picture(it) => screen.pictures.blocking_send(it).is_ok(),
                    Piece::Sound(it) => {
                        let _ = screen.sounds.try_send(it);
                        continue;
                    }
                };
                if !sent {
                    return;
                }
                std::thread::sleep(Duration::from_millis(33));
            }
        });
        Ok(())
    }

    fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
        if let Wish::Input(input) = wish {
            println!("hears {}", serde_json::to_string(input)?);
        }
        Ok(())
    }

    fn touches(&self) -> bool {
        true
    }

    fn types(&self) -> bool {
        true
    }

    fn stop(&self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        println!("not shown any more");
    }
}
