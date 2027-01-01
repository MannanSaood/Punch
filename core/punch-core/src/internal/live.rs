//! How fast packets go out.
//!
//! For files, BBR finds out what the way can take by sending as much as it can. It
//! cannot know that from little: for pictures of a screen, it took the little that
//! there was for the limit, and held them back for most of a second on a way that
//! could take a hundred times more. So once a connection is for something live,
//! there is only a limit for what is on the way at a time. Whoever sends that
//! **has to send less by itself when it arrives late**, as `punch-tv` does.

use iroh::endpoint::Connection;
use noq_proto::congestion::{Bbr3Config, Controller, ControllerFactory, ControllerMetrics};
use noq_proto::RttEstimator;
use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

/// Enough for 8 Mbit/s with 120 ms to the other side and back.
const MOST: u64 = 128 * 1024;
const LEAST: u64 = 24 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Config {
    bbr: Arc<Bbr3Config>,
    is_live: Arc<AtomicBool>,
}

impl ControllerFactory for Config {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Control {
            bbr: self.bbr.clone().build(now, mtu),
            is_live: self.is_live.clone(),
            window: MOST,
        })
    }
}

/// For this connection, and all others of its endpoint.
pub(crate) fn set_live(connection: &Connection) {
    for path in connection.paths().iter() {
        let control = connection.congestion_state(path.id());
        let control = control.and_then(|it| it.into_any().downcast::<Control>().ok());
        if let Some(control) = control {
            return control.is_live.store(true, Relaxed);
        }
    }
    tracing::debug!("this connection stays one for files");
}

#[derive(Debug)]
struct Control {
    bbr: Box<dyn Controller>,
    is_live: Arc<AtomicBool>,
    window: u64,
}

impl Controller for Control {
    fn on_sent(&mut self, now: Instant, bytes: u64, largest: u64) {
        self.bbr.on_sent(now, bytes, largest);
    }

    fn on_packet_sent(&mut self, now: Instant, bytes: u16, number: u64) {
        self.bbr.on_packet_sent(now, bytes, number);
    }

    fn on_cwnd_limited(&mut self) {
        self.bbr.on_cwnd_limited();
    }

    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        number: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.window = (self.window + bytes / 4).min(MOST);
        self.bbr.on_ack(now, sent, bytes, number, app_limited, rtt);
    }

    fn on_end_acks(&mut self, now: Instant, flying: u64, app_limited: bool, largest: Option<u64>) {
        self.bbr.on_end_acks(now, flying, app_limited, largest);
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        is_persistent: bool,
        is_ecn: bool,
        lost: u64,
        largest: u64,
    ) {
        // Single ones get lost on every Wi-Fi.
        if is_persistent || is_ecn {
            self.window = (self.window / 2).max(LEAST);
        }
        self.bbr
            .on_congestion_event(now, sent, is_persistent, is_ecn, lost, largest);
    }

    fn on_packet_lost(&mut self, bytes: u16, number: u64, now: Instant) {
        self.bbr.on_packet_lost(bytes, number, now);
    }

    fn on_spurious_congestion_event(&mut self) {
        self.bbr.on_spurious_congestion_event();
    }

    fn on_mtu_update(&mut self, mtu: u16) {
        self.bbr.on_mtu_update(mtu);
    }

    fn on_ack_frequency_update(&mut self, packets: u64, delay: std::time::Duration) {
        self.bbr.on_ack_frequency_update(packets, delay);
    }

    fn window(&self) -> u64 {
        if self.is_live.load(Relaxed) {
            self.window
        } else {
            self.bbr.window()
        }
    }

    fn metrics(&self) -> ControllerMetrics {
        if !self.is_live.load(Relaxed) {
            return self.bbr.metrics();
        }
        // Without a rate, the window goes out evenly over one way there and back.
        let mut metrics = ControllerMetrics::default();
        metrics.congestion_window = self.window;
        metrics
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            bbr: self.bbr.clone_box(),
            is_live: self.is_live.clone(),
            window: self.window,
        })
    }

    fn initial_window(&self) -> u64 {
        self.bbr.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
