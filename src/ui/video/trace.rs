//! Opt-in, local recording diagnostics. The trace never drives transport time.
use std::{
    fs::OpenOptions,
    io::{BufWriter, Write},
    path::Path,
    sync::mpsc::{SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

use fretforge::recording::clock::Observation;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const CALIBRATION_LIFETIME: Duration = Duration::from_secs(30);
const MAX_BROWSER_US: u64 = 7 * 24 * 60 * 60 * 1_000_000;
const MAX_ROWS: usize = 100_000;

#[derive(Clone)]
pub(super) struct TraceLog {
    start: Instant,
    rows: SyncSender<Value>,
}

impl TraceLog {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let start = Instant::now();
        let (rows, receiver) = sync_channel(256);
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        thread::Builder::new()
            .name("fretforge-sync-trace".into())
            .spawn(move || {
                let mut writer = BufWriter::new(file);
                for row in receiver.into_iter().take(MAX_ROWS) {
                    if serde_json::to_writer(&mut writer, &row).is_err()
                        || writer.write_all(b"\n").is_err()
                        || writer.flush().is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self { start, rows })
    }

    fn ms(&self, time: Instant) -> f64 {
        time.saturating_duration_since(self.start).as_secs_f64() * 1000.0
    }
}

#[derive(Clone, Copy, Debug)]
struct Alignment {
    /// Conversion to Rust-relative time is browser time plus an offset in this interval.
    lower_ms: f64,
    upper_ms: f64,
}

impl Alignment {
    fn from_exchange(t0: f64, b1: u64, b2: u64, t3: f64) -> Option<Self> {
        if b1 > b2 || b2 > MAX_BROWSER_US {
            return None;
        }
        let lower_ms = t0 - browser_ms(b1);
        let upper_ms = t3 - browser_ms(b2);
        (lower_ms <= upper_ms).then_some(Self { lower_ms, upper_ms })
    }

    fn width(self) -> f64 {
        self.upper_ms - self.lower_ms
    }

    fn latency(self, browser_us: u64, received_ms: f64) -> Option<[f64; 2]> {
        let delta = received_ms - browser_ms(browser_us);
        (delta >= self.lower_ms)
            .then_some([(delta - self.upper_ms).max(0.0), delta - self.lower_ms])
    }
}

fn browser_ms(us: u64) -> f64 {
    us as f64 / 1000.0
}

#[derive(Serialize)]
pub(super) struct Probe {
    session: Uuid,
    clock_probe: u32,
}

#[derive(Clone, Copy)]
struct Sample {
    sequence: u32,
    browser_us: u64,
    received: Instant,
}

pub(super) struct SessionTrace {
    log: TraceLog,
    session: Uuid,
    pending_probe: Option<(u32, Instant)>,
    last_probe: Option<Instant>,
    probe_id: u32,
    alignment: Option<(Alignment, Instant)>,
    previous: Option<Sample>,
    last_frame: Option<(Instant, Option<u32>)>,
}

#[derive(Default)]
pub(super) struct ProjectionTrace {
    pub computed_at: Option<Instant>,
    pub receipt: Option<Instant>,
    pub media_ms: Option<f64>,
    pub expanded_tick: Option<f64>,
    pub written_tick: Option<f64>,
    pub occurrence: Option<usize>,
    pub pass: Option<usize>,
    pub mode: Option<fretforge::recording::quick::SyncMode>,
    pub held: bool,
}

impl SessionTrace {
    pub fn new(log: TraceLog, session: Uuid) -> Self {
        Self {
            log,
            session,
            pending_probe: None,
            last_probe: None,
            probe_id: 0,
            alignment: None,
            previous: None,
            last_frame: None,
        }
    }

    pub fn probe(&mut self, now: Instant) -> Option<Probe> {
        if self
            .last_probe
            .is_some_and(|last| now.saturating_duration_since(last) < PROBE_INTERVAL)
        {
            return None;
        }
        self.probe_id = self.probe_id.checked_add(1)?;
        self.pending_probe = Some((self.probe_id, now));
        self.last_probe = Some(now);
        Some(Probe {
            session: self.session,
            clock_probe: self.probe_id,
        })
    }

    pub fn calibrated(&mut self, id: u32, b1: u64, b2: u64, received: Instant) -> bool {
        let Some((expected, sent)) = self.pending_probe else {
            return false;
        };
        if id != expected || received.saturating_duration_since(sent) > PROBE_INTERVAL {
            return false;
        }
        let rust_sent_ms = self.log.ms(sent);
        let rust_received_ms = self.log.ms(received);
        let Some(alignment) = Alignment::from_exchange(rust_sent_ms, b1, b2, rust_received_ms)
        else {
            return false;
        };
        self.pending_probe = None;
        // Prefer the narrowest bound seen recently. A queued reply must not
        // replace a tighter calibration just because it was more recent.
        if self.alignment.is_none_or(|(current, at)| {
            received.saturating_duration_since(at) > CALIBRATION_LIFETIME
                || alignment.width() <= current.width()
        }) {
            self.alignment = Some((alignment, received));
        }
        self.write(json!({
            "kind": "calibration", "probe": id,
            "rust_sent_ms": rust_sent_ms, "rust_received_ms": rust_received_ms,
            "browser_received_ms": browser_ms(b1), "browser_sent_ms": browser_ms(b2),
            "offset_range_ms": [alignment.lower_ms, alignment.upper_ms],
            "probe_uncertainty_ms": alignment.width(),
        }));
        true
    }

    pub fn sample(
        &mut self,
        sequence: u32,
        timestamp: Option<u64>,
        observation: Observation,
        duration_ms: u64,
    ) {
        let Some(browser_us) = timestamp.filter(|&us| us <= MAX_BROWSER_US) else {
            return;
        };
        let received = observation.observed_at;
        let received_ms = self.log.ms(received);
        let previous = self.previous.filter(|prior| browser_us >= prior.browser_us);
        let browser_interval_ms = previous.map(|prior| browser_ms(browser_us - prior.browser_us));
        let receipt_interval_ms = previous.map(|prior| {
            received
                .saturating_duration_since(prior.received)
                .as_secs_f64()
                * 1000.0
        });
        let latency = self
            .alignment
            .filter(|&(_, at)| received.saturating_duration_since(at) <= CALIBRATION_LIFETIME)
            .and_then(|(alignment, _)| alignment.latency(browser_us, received_ms));
        self.previous = Some(Sample {
            sequence,
            browser_us,
            received,
        });
        self.write(json!({
            "kind": "report", "report": sequence,
            "recording_ms": observation.position.0, "duration_ms": duration_ms,
            "browser_sample_ms": browser_ms(browser_us), "rust_received_ms": received_ms,
            "browser_interval_ms": browser_interval_ms, "receipt_interval_ms": receipt_interval_ms,
            "latency_change_ms": receipt_interval_ms.zip(browser_interval_ms).map(|(r,b)| r-b),
            "latency_range_ms": latency,
            "latency_estimate_ms": latency.map(|[low, high]| (low+high)/2.0),
            "rate_milli": observation.rate_milli, "discontinuity": observation.discontinuity,
            "player_state": format!("{:?}", observation.state),
        }));
    }

    pub fn frame(
        &mut self,
        now: Instant,
        projection: &ProjectionTrace,
        measure: Option<usize>,
        rendered: Option<(f64, eframe::egui::Pos2)>,
        scroll: eframe::egui::Vec2,
    ) {
        let sequence = self
            .previous
            .filter(|sample| projection.receipt == Some(sample.received))
            .map(|sample| sample.sequence);
        if self.last_frame.is_some_and(|(last, report)| {
            report == sequence && now.saturating_duration_since(last) < Duration::from_millis(100)
        }) {
            return;
        }
        self.last_frame = Some((now, sequence));
        self.write(json!({
            "kind": "frame", "rust_frame_ms": self.log.ms(now), "report": sequence,
            "rust_projection_ms": projection.computed_at.map(|at| self.log.ms(at)),
            "projected_recording_ms": projection.media_ms, "expanded_tick": projection.expanded_tick,
            "projected_written_tick": projection.written_tick,
            "measure": measure.map(|index| index + 1),
            "expanded_occurrence": projection.occurrence.map(|index| index + 1),
            "measure_pass": projection.pass, "held": projection.held,
            "sync_mode": projection.mode,
            "painted_written_tick": rendered.map(|(tick, _)| tick),
            "cursor_xy_points": rendered.map(|(_, p)| [p.x,p.y]),
            "scroll_xy_points": [scroll.x,scroll.y],
        }));
    }

    pub(super) fn write(&self, mut row: Value) -> bool {
        row["session"] = json!(self.session);
        row["rust_trace_ms"] = json!(self.log.ms(Instant::now()));
        self.log.rows.try_send(row).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::recording::{
        Milliseconds,
        clock::{Clock, PlaybackState},
    };

    #[test]
    fn time_probe_bounds_latency_across_distinct_origins_and_asymmetric_delivery() {
        // Browser origin is 20 seconds earlier. Outbound delay is 2 ms,
        // browser work takes 1 ms, and the response takes 8 ms.
        let calibration = Alignment::from_exchange(100.0, 20_102_000, 20_103_000, 111.0).unwrap();
        assert_eq!(
            [calibration.lower_ms, calibration.upper_ms],
            [-20_002.0, -19_992.0]
        );
        assert_eq!(calibration.latency(21_000_000, 1012.0), Some([4.0, 14.0]));
        assert_eq!(calibration.latency(21_000_000, 900.0), None);
        assert!(Alignment::from_exchange(100.0, 2000, 1000, 111.0).is_none());
    }

    #[test]
    fn trace_distinguishes_constant_latency_from_a_growing_delivery_queue() {
        let epoch = Instant::now();
        let (rows, receiver) = sync_channel(12);
        let mut trace = SessionTrace::new(TraceLog { start: epoch, rows }, Uuid::nil());
        let probe = trace.probe(epoch).unwrap();
        assert!(!trace.calibrated(
            probe.clock_probe + 1,
            20_002_000,
            20_003_000,
            epoch + Duration::from_millis(5)
        ));
        assert!(trace.calibrated(
            probe.clock_probe,
            20_002_000,
            20_003_000,
            epoch + Duration::from_millis(5)
        ));
        let mut clock = Clock::default();
        let _ = receiver.try_recv().unwrap();
        for (sequence, delay) in [10_u64, 10, 90, 170].into_iter().enumerate() {
            let sampled = 1000 + sequence as u64 * 250;
            let received = epoch + Duration::from_millis(sampled + delay);
            clock.observe(
                Milliseconds(sampled),
                1500,
                PlaybackState::Playing,
                received,
                false,
            );
            trace.sample(
                sequence as u32 + 1,
                Some((20_000 + sampled) * 1000),
                clock.latest().unwrap(),
                60_000,
            );
            let row = receiver.try_recv().unwrap();
            assert_eq!(row["recording_ms"], sampled);
            assert!((row["latency_estimate_ms"].as_f64().unwrap() - delay as f64).abs() < 1e-8);
            if sequence > 0 {
                assert_eq!(row["browser_interval_ms"], 250.0);
                let shift = if sequence == 1 { 0.0 } else { 80.0 };
                assert!((row["latency_change_ms"].as_f64().unwrap() - shift).abs() < 1e-8);
            }
        }
        let receipt = clock.latest().unwrap().observed_at;
        trace.frame(
            receipt + Duration::from_millis(20),
            &ProjectionTrace {
                computed_at: Some(receipt),
                receipt: Some(receipt),
                media_ms: Some(1780.0),
                expanded_tick: Some(12.5),
                written_tick: Some(6.0),
                occurrence: Some(7),
                pass: Some(2),
                mode: Some(fretforge::recording::quick::SyncMode::Advanced),
                held: false,
            },
            Some(3),
            Some((6.0, eframe::egui::pos2(123.0, 42.0))),
            eframe::egui::vec2(200.0, 300.0),
        );
        let row = receiver.try_recv().unwrap();
        assert_eq!(row["report"], 4);
        assert_eq!(row["expanded_occurrence"], 8);
        assert_eq!(row["painted_written_tick"], 6.0);
        assert_eq!(row["measure"], 4);
        assert_eq!(row["cursor_xy_points"], json!([123.0, 42.0]));
    }
}
