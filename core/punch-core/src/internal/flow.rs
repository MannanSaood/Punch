//! How much may be on the way at a time.
//!
//! BBR finds out what a line can take by sending as much as it can. A film, a game
//! or a terminal sends less than that, and after each lost packet BBR takes the
//! little that there was for all that the line can do. Then a film through a port
//! gets stuck on a line that is fast enough. So this remembers what really arrived
//! in a short time, and does not go below that as long as there are pauses, until
//! the line is full.

use noq_proto::congestion::{Bbr3Config, Controller, ControllerFactory, ControllerMetrics};
use noq_proto::RttEstimator;
use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long to measure, at least.
const MEASURE: Duration = Duration::from_millis(100);
/// After so long without a pause, BBR knows it better.
const BUSY: Duration = Duration::from_secs(3);
/// More than that is lost only if too much is on the way.
const MANY_LOST: f64 = 0.1;
/// So much longer than usual takes a packet that waits in a full line.
const WAITING: Duration = Duration::from_millis(60);

#[derive(Debug, Default)]
pub(crate) struct Config(Arc<Bbr3Config>);

impl ControllerFactory for Config {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Flow {
            bbr: self.0.clone().build(now, mtu),
            proven: 0.0,
            paused: now,
            began: now,
            now,
            arrived: 0,
            lost: 0,
            fastest: Duration::ZERO,
        })
    }
}

#[derive(Debug)]
struct Flow {
    bbr: Box<dyn Controller>,
    /// Bytes a second that arrived here once.
    proven: f64,
    /// When there was nothing to send.
    paused: Instant,
    /// Of what is measured now
    began: Instant,
    now: Instant,
    arrived: u64,
    lost: u64,
    /// To the other side and back.
    fastest: Duration,
}

impl Flow {
    /// `way` is how long it takes to the other side and back, and `fastest` the least
    /// that it ever took.
    fn measure(&mut self, now: Instant, way: Duration, fastest: Duration) {
        self.now = now;
        self.fastest = fastest;
        let took = now.saturating_duration_since(self.began);
        if took < MEASURE.max(way) {
            return;
        }
        let lost = self.lost as f64 / (self.lost + self.arrived).max(1) as f64;
        let is_full = lost > MANY_LOST || way > fastest * 2 + WAITING;
        let speed = self.arrived as f64 / took.as_secs_f64();
        self.proven = if is_full {
            (self.proven * 0.85).max(speed.min(self.proven))
        } else {
            self.proven.max(speed)
        };
        (self.began, self.arrived, self.lost) = (now, 0, 0);
    }

    fn least(&self) -> u64 {
        if self.now.saturating_duration_since(self.paused) > BUSY {
            return 0;
        }
        let time = self.fastest * 2 + Duration::from_millis(10);
        (self.proven * time.as_secs_f64()) as u64
    }
}

impl Controller for Flow {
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
        if app_limited {
            self.paused = now;
        }
        self.arrived += bytes;
        self.measure(now, rtt.get(), rtt.min());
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
        if is_persistent || is_ecn {
            self.proven /= 2.0;
        }
        self.bbr
            .on_congestion_event(now, sent, is_persistent, is_ecn, lost, largest);
    }

    fn on_packet_lost(&mut self, bytes: u16, number: u64, now: Instant) {
        self.lost += u64::from(bytes);
        self.bbr.on_packet_lost(bytes, number, now);
    }

    fn on_spurious_congestion_event(&mut self) {
        self.bbr.on_spurious_congestion_event();
    }

    fn on_mtu_update(&mut self, mtu: u16) {
        self.bbr.on_mtu_update(mtu);
    }

    fn on_ack_frequency_update(&mut self, packets: u64, delay: Duration) {
        self.bbr.on_ack_frequency_update(packets, delay);
    }

    fn window(&self) -> u64 {
        self.bbr.window().max(self.least())
    }

    fn metrics(&self) -> ControllerMetrics {
        let mut all = self.bbr.metrics();
        all.congestion_window = self.window();
        // BBR sends so evenly that it does not notice when a line could take more.
        // Without this, the window goes out a little faster than in the time to the
        // other side and back.
        all.pacing_rate = None;
        all
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            bbr: self.bbr.clone_box(),
            ..*self
        })
    }

    fn initial_window(&self) -> u64 {
        self.bbr.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAY: Duration = Duration::from_millis(40);

    fn flow(now: Instant) -> Flow {
        let config = Arc::new(Config::default());
        *config.build(now, 1200).into_any().downcast().unwrap()
    }

    /// A second of sending.
    fn pass(flow: &mut Flow, now: &mut Instant, arrived: u64, lost: u64, way: Duration) {
        for _ in 0..10 {
            *now += MEASURE;
            flow.arrived += arrived / 10;
            flow.lost += lost / 10;
            flow.measure(*now, way, WAY);
        }
    }

    #[test]
    fn remembers_what_arrived_while_little_is_sent() {
        let mut now = Instant::now();
        let mut flow = flow(now);
        pass(&mut flow, &mut now, 10_000_000, 0, WAY);
        let fast = flow.least();
        assert!(fast >= 400_000, "{fast} for 10 MB/s and 40 ms");

        // Single ones get lost on every Wi-Fi.
        for _ in 0..60 {
            flow.paused = now;
            pass(&mut flow, &mut now, 100_000, 3_000, WAY);
        }
        assert_eq!(flow.least(), fast);
    }

    #[test]
    fn a_full_line_gets_less() {
        for (lost, way) in [(5_000_000, WAY), (0, WAY * 10)] {
            let mut now = Instant::now();
            let mut flow = flow(now);
            pass(&mut flow, &mut now, 10_000_000, 0, WAY);
            let before = flow.least();
            for _ in 0..6 {
                flow.paused = now;
                pass(&mut flow, &mut now, 1_000_000, lost, way);
            }
            assert!(flow.least() < before / 5, "{} of {before}", flow.least());
        }
    }

    #[test]
    fn bbr_decides_while_there_is_always_something_to_send() {
        let mut now = Instant::now();
        let mut flow = flow(now);
        pass(&mut flow, &mut now, 10_000_000, 0, WAY);
        assert!(flow.window() > flow.bbr.window());
        for _ in 0..4 {
            pass(&mut flow, &mut now, 10_000_000, 0, WAY);
        }
        assert_eq!(flow.window(), flow.bbr.window());
    }
}
