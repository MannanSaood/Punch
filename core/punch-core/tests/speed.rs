//! How fast one computer can send to itself. Nothing but its processor and its
//! disk limits that. Only on request:
//! `cargo test --release -p punch-core --test speed -- --ignored --nocapture`

mod common;

use iroh::endpoint::{presets, Connection, Endpoint, QuicTransportConfig, RelayMode};
use noq_proto::congestion::Bbr3Config;
use punch_core::transfer::{FileReceiver, FileSender};
use punch_core::{OperationContext, SessionEvent};
use std::sync::Arc;
use std::time::Instant;

const MB: u64 = 1024 * 1024;

fn show(name: &str, bytes: u64, began: Instant) {
    let seconds = began.elapsed().as_secs_f64();
    println!(
        "{name:<44} {:>7.0} MB/s  ({seconds:.2} s)",
        bytes as f64 / 1e6 / seconds
    );
}

async fn connected(config: QuicTransportConfig) -> (Endpoint, Endpoint, Connection, Connection) {
    let open = async || {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .transport_config(config.clone())
            .alpns(vec![b"speed".to_vec()])
            .bind()
            .await
            .unwrap()
    };
    let (one, two) = (open().await, open().await);
    let address = two.addr();
    let accepting = two.clone();
    let accepted = tokio::spawn(async move { accepting.accept().await.unwrap().await.unwrap() });
    let here = one.connect(address, b"speed").await.unwrap();
    (one, two, here, accepted.await.unwrap())
}

/// Without files and checksums.
async fn raw(name: &str, config: QuicTransportConfig) {
    const STREAMS: u64 = 8;
    let bytes = 512 * MB;
    let (one, two, here, there) = connected(config).await;
    let began = Instant::now();
    let receiving = tokio::spawn(async move {
        let mut all = tokio::task::JoinSet::new();
        for _ in 0..STREAMS {
            let mut stream = there.accept_uni().await.unwrap();
            all.spawn(async move {
                let mut buffer = vec![0; 256 * 1024];
                while stream.read(&mut buffer).await.unwrap().is_some() {}
            });
        }
        all.join_all().await;
        there
    });
    let mut all = tokio::task::JoinSet::new();
    for _ in 0..STREAMS {
        let mut stream = here.open_uni().await.unwrap();
        all.spawn(async move {
            let buffer = vec![7; 256 * 1024];
            for _ in 0..bytes / STREAMS / buffer.len() as u64 {
                stream.write_all(&buffer).await.unwrap();
            }
            stream.finish().unwrap();
            let _ = stream.stopped().await;
        });
    }
    all.join_all().await;
    let _there = receiving.await.unwrap();
    show(name, bytes, began);
    one.close().await;
    two.close().await;
}

async fn files(size: u64) {
    let home = common::setup().join(format!("speed-{size}"));
    std::fs::create_dir_all(home.join("in")).unwrap();
    let file = home.join("file.bin");
    let words = (0..size / 8).map(|n: u64| n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    std::fs::write(&file, words.flat_map(u64::to_le_bytes).collect::<Vec<_>>()).unwrap();
    let (server, _) = common::honest().await;
    let began = Instant::now();
    let sender = FileSender::open(&server, &file, OperationContext::default())
        .await
        .unwrap();
    show(
        &format!("{} MB: checksum before the code", size / MB),
        size,
        began,
    );
    let code = sender.code().reveal().to_string();
    let sending = tokio::spawn(sender.send(1));
    let context = OperationContext::default();
    let mut events = context.subscribe();
    let receiver = FileReceiver::open(&server, &code, context).await.unwrap();
    let began = tokio::spawn(async move {
        let (mut first, mut last) = (None, None);
        while let Ok(event) = events.recv().await {
            if let SessionEvent::TransferProgress(it) = event {
                if it.transferred > 0 {
                    first.get_or_insert_with(Instant::now);
                }
                if it.transferred >= size && last.is_none() {
                    last = Some(Instant::now());
                }
            }
        }
        (first, last)
    });
    receiver.accept(&home.join("in")).await.unwrap();
    let end = Instant::now();
    let _ = sending.await;
    let (first, last) = began.await.unwrap();
    let (first, last) = (first.unwrap(), last.unwrap_or(end));
    let rate = |to: Instant| size as f64 / 1e6 / (to - first).as_secs_f64();
    println!(
        "{} MB: {:.0} MB/s until the last byte, {:.0} MB/s with the check after it ({:.2} + {:.2} s)",
        size / MB, rate(last), rate(end), (last - first).as_secs_f64(), (end - last).as_secs_f64()
    );
    std::fs::remove_dir_all(&home).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "only measures"]
async fn speed() {
    let piece = vec![7u8; 256 * 1024];
    let began = Instant::now();
    let mut hasher = sha2::Sha512::default();
    (0..2048).for_each(|_| sha2::Digest::update(&mut hasher, &piece));
    std::hint::black_box(sha2::Digest::finalize(hasher));
    show("SHA-512, one core", 512 * MB, began);
    let config = QuicTransportConfig::builder;
    let bbr = || config().congestion_controller_factory(Arc::new(Bbr3Config::default()));
    let (packets, time) = (u32::MAX, 2.0);
    let large = || {
        bbr()
            .stream_receive_window(4_000_000u32.into())
            .receive_window(32_000_000u32.into())
            .send_window(32_000_000)
    };
    let rounds = if std::env::var_os("NO_RAW").is_some() {
        0
    } else {
        2
    };
    for _ in 0..rounds {
        raw("QUIC alone, CUBIC", config().build()).await;
        raw("  BBR", bbr().build()).await;
        let it = bbr().packet_threshold(packets);
        raw("  BBR, no limit of packets", it.build()).await;
        let it = bbr().time_threshold(time);
        raw("  BBR, later", it.build()).await;
        let it = bbr().packet_threshold(packets).time_threshold(time);
        raw("  BBR, both", it.build()).await;
        raw("  BBR, large windows", large().build()).await;
        let it = large().packet_threshold(packets).time_threshold(time);
        raw("  BBR, all, as Punch has it", it.build()).await;
    }
    for size in [128 * MB, 1024 * MB] {
        files(size).await;
    }
}
