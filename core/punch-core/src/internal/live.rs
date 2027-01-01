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
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

/// Pictures: more than `punch-tv` ever has on the way, because it stops by itself
/// long before. With a lower limit, a Wi-Fi that was gone for a moment stopped them
/// for seconds: all that was allowed was lost, and QUIC waits longer and longer
/// before it asks for that.
pub(crate) const PICTURES: u64 = 1024 * 1024;
/// Short answers, and whatever a TV says, which nobody can trust.
pub(crate) const ANSWERS: u64 = 128 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Config {
    flow: Arc<super::flow::Config>,
    /// How much may be on the way. Nothing is shown live with 0.
    most: Arc<AtomicU64>,
}

impl ControllerFactory for Config {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Control {
            flow: self.flow.clone().build(now, mtu),
            most: self.most.clone(),
            less: 0,
        })
    }
}

/// For this connection, and all others of its endpoint.
pub(crate) fn set_live(connection: &Connection, most: u64) {
    for path in connection.paths().iter() {
        let control = connection.congestion_state(path.id());
        let control = control.and_then(|it| it.into_any().downcast::<Control>().ok());
        if let Some(control) = control {
            return control.most.store(most, Relaxed);
        }
    }
    tracing::debug!("this connection stays one for files");
}

#[derive(Debug)]
struct Control {
    flow: Box<dyn Controller>,
    most: Arc<AtomicU64>,
    /// How much less than that it is for now.
    less: u64,
}

impl Control {
    fn live(&self) -> Option<u64> {
        let most = self.most.load(Relaxed);
        (most > 0).then(|| most.saturating_sub(self.less).max(most / 8))
    }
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
        self.less = self.less.saturating_sub(bytes / 4);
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
        if let Some(window) = self.live().filter(|_| is_persistent || is_ecn) {
            self.less = self.most.load(Relaxed) - window / 2;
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
        self.live().unwrap_or_else(|| self.flow.window())
    }

    fn metrics(&self) -> ControllerMetrics {
        let Some(window) = self.live() else {
            return self.flow.metrics();
        };
        // Without a rate, the window goes out evenly over one way there and back.
        let mut metrics = ControllerMetrics::default();
        metrics.congestion_window = window;
        metrics
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            flow: self.flow.clone_box(),
            most: self.most.clone(),
            less: self.less,
        })
    }

    fn initial_window(&self) -> u64 {
        self.flow.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
