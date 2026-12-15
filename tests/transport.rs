use std::time::{Duration, Instant};

#[test]
fn silent_loop_keeps_overshoot_and_holds_position_during_rest() {
    let song = fretforge::music::Song::blank();
    let mut transport = fretforge::transport::Transport::new(&song);
    let now = Instant::now();
    let range = fretforge::audio::practice::LoopRange {
        start: 0.5,
        end: 1.0,
    };
    transport.seek_seconds(range.start, now);
    transport.play(now);
    let paused_between_loops = now + Duration::from_millis(550);
    transport.wrap_preview(range, 0.1, paused_between_loops);
    assert!(transport.preview_waiting(paused_between_loops));
    assert_eq!(
        transport.playback_seconds(paused_between_loops),
        range.start
    );
    let advance = now + Duration::from_millis(650);
    assert!(!transport.preview_waiting(advance));
    assert!((transport.playback_seconds(advance) - 0.55).abs() < 1e-9);
    let late_frame = now + Duration::from_millis(1900);
    transport.wrap_preview(range, 0.1, late_frame);
    assert!((transport.playback_seconds(late_frame) - 0.6).abs() < 1e-9);
}

use fretforge::{
    music::{Meter, Song, Tempo},
    transport::{State, Timeline, Transport},
};

fn score() -> Song {
    let mut song = Song::blank();
    song.measures.push(song.measures[0].clone());
    song.measures[1].meter = Meter {
        beats: 7,
        denominator: 8,
    };
    song.tempos.push(Tempo {
        tick: 480,
        milli_bpm: 60_000,
    });
    song.tempos.push(Tempo {
        tick: 1920,
        milli_bpm: 240_000,
    });
    song
}

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
}

#[test]
fn tempo_and_meter_conversion_across_boundaries() {
    let timeline = Timeline::new(&score());
    assert_eq!(timeline.starts(), [0, 1920, 3600]);
    near(timeline.seconds_at(1920.0), 3.5);
    near(timeline.tick_at(0.75), 600.0);
    near(timeline.tick_at(3.625), 2160.0);
    let position = timeline
        .position(2160.5)
        .unwrap_or_else(|| panic!("expected position"));
    assert_eq!(
        (position.measure, position.beat, position.milli_bpm),
        (1, 1, 240_000)
    );
    assert_eq!(position.meter.beats, 7);
    near(timeline.tick_at(999.0), 3600.0);
}

#[test]
fn silent_preview_uses_elapsed_time_pause_resume_seek_speed_and_stop() {
    let mut transport = Transport::new(&score());
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    assert_eq!(transport.state(), State::Stopped);
    transport.play(now);
    near(transport.update(at(250)), 240.0);
    near(transport.update(at(750)), 600.0);
    transport.pause(at(750));
    near(transport.update(at(1750)), 600.0);
    transport.set_speed(2.0, at(1750));
    transport.play(at(1750));
    near(transport.update(at(2000)), 840.0);
    transport.seek(1920, at(2000));
    near(transport.update(at(2062)), 2158.08);
    transport.set_speed(0.5, at(2062));
    near(transport.update(at(2312)), 2398.08);
    near(transport.update(at(20_000)), 3600.0);
    assert_eq!(transport.state(), State::Paused);
    transport.play(at(20_000));
    near(transport.update(at(20_100)), 48.0);
    transport.stop();
    assert_eq!(transport.state(), State::Stopped);
    near(transport.update(at(20_500)), 0.0);
    transport.seek(120, at(20_500));
    assert_eq!(transport.state(), State::Paused);
    near(transport.update(at(21_000)), 120.0);
}

#[test]
fn irregular_import_rounding_preserves_cumulative_beat_boundaries() {
    let mut song = Song::blank();
    song.measures = vec![song.measures[0].clone(); 2048];
    song.tempos = (0..2048)
        .map(|measure| Tempo {
            tick: measure * 1920,
            milli_bpm: if measure % 2 == 0 { 133_333 } else { 89_123 },
        })
        .collect();
    let timeline = Timeline::new(&song);
    let round = |index: u64| (index * 480 + 3) / 7;
    let mut total = 0;
    for index in 0..(2048 * 4 * 7) {
        let length = round(index + 1) - round(index);
        assert!(matches!(length, 68 | 69));
        total += length;
        if (index + 1) % 7 == 0 {
            assert_eq!(total, (index + 1) / 7 * 480);
        }
    }
    assert_eq!(total, timeline.end());
    for tick in (0..total).step_by(997) {
        near(
            timeline.tick_at(timeline.seconds_at(tick as f64)),
            tick as f64,
        );
    }
}

#[test]
fn empty_timeline_is_inert() {
    let mut transport = Transport::default();
    let now = Instant::now();
    transport.play(now);
    near(transport.update(now), 0.0);
    assert!(transport.timeline().position(0.0).is_none());
}
