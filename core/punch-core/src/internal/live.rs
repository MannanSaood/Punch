//! How much may be on the way at a time if something is shown live.
//!
//! For everything else, `flow` finds out what the way can take. It cannot know that
//! from little: pictures of a screen were held back for most of a second on a way
//! that could take a hundred times more. So once a connection is for something live,
//! there is only a limit. Whoever sends that **has to send less by itself when it
//! arrives late**, as `punch-tv` does.

use iroh::endpoint::Connection;
use noq_proto::congestion::{Controller, ControllerFactory, ControllerMetrics};
use noq_proto::RttEstimator;
use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

/// Bytes a second that may always be on the way: 16 Mbit/s, twice of what pictures
/// have at most, because some are much larger than others. With a fixed number of
/// bytes, those filled a way to the other side of the world, and what was lost had
/// to wait behind them.
const RATE: f64 = 2_000_000.0;
/// Near the other side it takes less than that.
const USUAL: u64 = 128 * 1024;
const MOST: u64 = 640 * 1024;
const LEAST: u64 = 24 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Config {
    flow: Arc<super::flow::Config>,
    is_live: Arc<AtomicBool>,
}

impl ControllerFactory for Config {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Control {
            flow: self.flow.clone().build(now, mtu),
            is_live: self.is_live.clone(),
            window: USUAL,
            most: USUAL,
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
    flow: Box<dyn Controller>,
    is_live: Arc<AtomicBool>,
    window: u64,
    /// What it grows to on this way.
    most: u64,
}

impl Controller for Control {
    fn on_sent(&mut self, now: Instant, bytes: u64, largest: u64) {
        self.flow.on_sent(now, bytes, largest);
    }

    fn on_packet_sent(&mut self, now: Instant, bytes: u16, number: u64) {
        self.flow.on_packet_sent(now, bytes, number);
    }

    fn on_cwnd_limited(&mut self) {
        self.flow.on_cwnd_limited();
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
        // The least, or a line that is full would look like one that is long.
        self.most = ((rtt.min().as_secs_f64() * RATE) as u64).clamp(USUAL, MOST);
        self.window = (self.window + bytes / 4).min(self.most);
        self.flow.on_ack(now, sent, bytes, number, app_limited, rtt);
    }

    fn on_end_acks(&mut self, now: Instant, flying: u64, app_limited: bool, largest: Option<u64>) {
        self.flow.on_end_acks(now, flying, app_limited, largest);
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
        self.flow
            .on_congestion_event(now, sent, is_persistent, is_ecn, lost, largest);
    }

    fn on_packet_lost(&mut self, bytes: u16, number: u64, now: Instant) {
        self.flow.on_packet_lost(bytes, number, now);
    }

    fn on_spurious_congestion_event(&mut self) {
        self.flow.on_spurious_congestion_event();
    }

    fn on_mtu_update(&mut self, mtu: u16) {
        self.flow.on_mtu_update(mtu);
    }

    fn on_ack_frequency_update(&mut self, packets: u64, delay: std::time::Duration) {
        self.flow.on_ack_frequency_update(packets, delay);
    }

    fn window(&self) -> u64 {
        if self.is_live.load(Relaxed) {
            self.window
        } else {
            self.flow.window()
        }
    }

    fn metrics(&self) -> ControllerMetrics {
        if !self.is_live.load(Relaxed) {
            return self.flow.metrics();
        }
        // Without a rate, the window goes out evenly over one way there and back.
        let mut metrics = ControllerMetrics::default();
        metrics.congestion_window = self.window;
        metrics
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            flow: self.flow.clone_box(),
            is_live: self.is_live.clone(),
            window: self.window,
            most: self.most,
        })
    }

    fn initial_window(&self) -> u64 {
        self.flow.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
