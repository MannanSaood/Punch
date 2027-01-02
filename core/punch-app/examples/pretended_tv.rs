//! A TV with Google Cast that only counts, for the test of the app on a phone.
//! Not part of any release.
//!
//! ```text
//! pretended_tv <address> <file for the pictures>
//! ```

use anyhow::Context;
use punch_tv::fake::{Fake, Mood};
use std::io::Write;
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let address = args.next().context("which address?")?;
    let mut file = std::fs::File::create(args.next().context("which file?")?)?;
    let mut tv = Fake::start_at(&address, Mood::Good, 0).await;
    println!("waits");
    let count = async {
        let (mut pictures, mut sounds) = (0, 0);
        loop {
            tokio::select! {
                Some(it) = tv.shown.recv() => {
                    if it.is_sound {
                        sounds += 1;
                        continue;
                    }
                    pictures += 1;
                    file.write_all(&it.data)?;
                    // What a decoder has to know first
                    let whole = it.data.starts_with(&[0, 0, 0, 1, 0x67]);
                    println!("picture {pictures}{}", if whole { " whole" } else { "" });
                }
                Some(it) = tv.said.recv() => println!("said {it}"),
                else => break,
            }
        }
        println!("over, {pictures} pictures and {sounds} of sound");
        anyhow::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(300), count).await?
}
