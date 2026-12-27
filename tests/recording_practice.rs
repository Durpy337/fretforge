use std::time::{Duration, Instant};

use fretforge::{
    audio::{practice::Trainer, repeats::PlaybackMap},
    music::{Song, Tempo},
    project::Project,
    recording::{
        Milliseconds, Recording,
        clock::{Clock, PlaybackState::*},
        practice::{Action, CountIn, Frame, MediaLoop, Run, progression},
        reference::ReferenceMap,
        sync::{SyncMarker, SyncPosition, SyncScore},
    },
    transport::Timeline,
};
use uuid::Uuid;

struct Player {
    now: Instant,
    clock: Clock,
    rate: u16,
}

impl Player {
    fn new() -> Self {
        Self {
            now: Instant::now(),
            clock: Clock::default(),
            rate: 1000,
        }
    }

    fn report(
        &mut self,
        run: &mut Run,
        elapsed: u64,
        position: u64,
        state: fretforge::recording::clock::PlaybackState,
        seek: bool,
    ) -> Option<Action> {
        self.now += Duration::from_millis(elapsed);
        self.clock
            .observe(Milliseconds(position), self.rate, state, self.now, seek);
        self.poll(run, false, false)
    }

    fn poll(&self, run: &mut Run, pending: bool, failed: bool) -> Option<Action> {
        run.update(Frame {
            now: self.now,
            observation: self.clock.latest(),
            pending,
            failed,
        })
    }

    fn cross(&mut self, run: &mut Run, mut position: u64) -> Action {
        loop {
            position += u64::from(self.rate) / 4;
            let action = self.report(run, 250, position, Playing, false);
            if position >= run.range.b {
                return action.expect("an observed boundary crossing must request a transition");
            }
            assert_eq!(action, None);
        }
    }
}

fn playing_run() -> (Run, Player) {
    let mut run = Run::new(MediaLoop { a: 2000, b: 4000 }, 0.0);
    let mut player = Player::new();
    run.start(Duration::ZERO);
    assert_eq!(
        player.report(&mut run, 0, 2000, Ready, false),
        Some(Action::Play)
    );
    assert_eq!(player.report(&mut run, 90, 2000, Playing, false), None);
    (run, player)
}

#[test]
fn a_thousand_passes_always_seek_the_immutable_boundary_and_count_one_confirmed_pass() {
    let (mut run, mut player) = playing_run();
    let mut landing = 2000;
    let mut worst_overshoot = 0;
    for n in 1..=1000 {
        assert_eq!(player.cross(&mut run, landing), Action::Seek(2000));
        let at = player.clock.latest().unwrap().position.0;
        worst_overshoot = worst_overshoot.max(at - 4000);
        assert_eq!(run.total, n - 1);
        // An old report and a delayed confirmation cannot dispatch a second seek.
        player.now += Duration::from_millis(600);
        assert_eq!(player.poll(&mut run, true, false), None);
        assert_eq!(run.total, n - 1);
        landing = 2000 + u64::from(n % 90);
        assert_eq!(player.report(&mut run, 0, landing, Playing, true), None);
        assert_eq!(run.total, n);
        assert_eq!(player.poll(&mut run, false, false), None);
        assert_eq!(run.total, n);
    }
    println!(
        "1,000 passes, fixed A 2000 ms, simulated overshoot ≤{worst_overshoot} ms, zero target drift"
    );
}

#[test]
fn a_loop_acts_when_the_estimate_reaches_b_then_counts_in_at_a() {
    let (mut run, mut player) = playing_run();
    let position = Timeline::new(&Song::blank()).position(0.0).unwrap();
    run.repeat_count = CountIn::new(position, 1);
    for at in (2250..=3750).step_by(250) {
        assert_eq!(player.report(&mut run, 250, at, Playing, false), None);
    }
    assert_eq!(run.hold_at(Playing), Some(3999));
    let frame = |player: &Player| Frame {
        now: player.now,
        observation: player.clock.latest(),
        pending: false,
        failed: false,
    };
    assert_eq!(
        run.until_end(frame(&player)),
        Some(Duration::from_millis(250))
    );
    player.now += Duration::from_millis(240);
    assert_eq!(player.poll(&mut run, false, false), None);
    // No new report is needed. The next one could be a quarter of a second past B.
    player.now += Duration::from_millis(10);
    assert_eq!(player.poll(&mut run, false, false), Some(Action::Pause));
    assert_eq!(run.hold_at(Paused), Some(3999));
    assert_eq!(
        player.report(&mut run, 60, 4040, Paused, false),
        Some(Action::Seek(2000))
    );
    assert_eq!(player.report(&mut run, 100, 2000, Paused, true), None);
    assert_eq!(run.pulses(player.now), Some(4));
    assert_eq!(player.report(&mut run, 1100, 2000, Paused, false), None);
    assert_eq!(run.pulses(player.now), Some(2));
    assert_eq!(run.total, 0);
    assert_eq!(
        player.report(&mut run, 900, 2000, Paused, false),
        Some(Action::Play)
    );
    assert_eq!(player.report(&mut run, 100, 2000, Playing, false), None);
    assert_eq!((run.total, run.pulses(player.now)), (1, None));
}

#[test]
fn delayed_failed_and_manual_interruption_cannot_commit_a_pass() {
    let (mut run, mut player) = playing_run();
    assert_eq!(player.cross(&mut run, 2000), Action::Seek(2000));
    assert_eq!(player.report(&mut run, 250, 4000, Buffering, false), None);
    assert_eq!(run.total, 0);
    run.pause();
    assert_eq!(player.report(&mut run, 250, 2015, Playing, true), None);
    assert_eq!(run.total, 0);
    assert!(run.paused());

    run.start(Duration::ZERO);
    assert_eq!(player.poll(&mut run, false, false), Some(Action::Pause));
    assert_eq!(player.poll(&mut run, false, true), None);
    assert!(run.paused());

    let (mut run, mut player) = playing_run();
    assert_eq!(player.cross(&mut run, 2000), Action::Seek(2000));
    assert_eq!(player.report(&mut run, 80, 1990, Paused, true), None);
    assert!(run.paused());
    assert_eq!(run.total, 0);
    assert_eq!(player.report(&mut run, 700, 2050, Playing, false), None);
}

#[test]
fn buffering_and_stale_timing_cannot_complete_a_pass() {
    let (mut run, mut player) = playing_run();
    assert_eq!(player.report(&mut run, 250, 2250, Playing, false), None);
    player.now += Duration::from_millis(900);
    assert_eq!(player.poll(&mut run, false, false), None);
    assert_eq!(player.report(&mut run, 100, 2250, Buffering, false), None);
    assert_eq!(player.report(&mut run, 100, 2250, Playing, false), None);
    assert_eq!(player.report(&mut run, 250, 2500, Playing, false), None);
    assert_eq!(player.cross(&mut run, 2500), Action::Seek(2000));
    assert_eq!(player.report(&mut run, 220, 2030, Playing, true), None);
    assert_eq!(run.total, 0);
    assert_eq!(player.cross(&mut run, 2030), Action::Seek(2000));
    assert_eq!(player.report(&mut run, 230, 2025, Playing, true), None);
    assert_eq!(run.total, 1);
    assert_eq!(player.report(&mut run, 250, 5000, Playing, true), None);
    assert!(run.paused());
    assert_eq!(run.total, 1);
}

#[test]
fn training_uses_confirmed_rates_counts_completed_stages_and_finishes_at_target() {
    let settings = Trainer {
        repetitions: 1,
        stop_at_target: true,
        ..Trainer::default()
    };
    let rates = progression(settings, &[1000, 750, 500, 750, 1500, 2300]);
    assert_eq!(rates, [500, 750, 1000]);
    assert!(progression(settings, &[100, 8000]).is_empty());
    let mut run = Run::new(MediaLoop { a: 2000, b: 4000 }, 0.3);
    let mut player = Player::new();
    assert!(run.train(settings, rates, Duration::from_millis(300)));
    assert_eq!(
        player.report(&mut run, 0, 2000, Ready, false),
        Some(Action::Rate(500))
    );
    assert_eq!(player.report(&mut run, 200, 2000, Ready, false), None);
    player.rate = 500;
    assert_eq!(player.report(&mut run, 100, 2000, Ready, false), None);
    assert!(run.countdown(player.now).unwrap() > 0.29);
    assert_eq!(
        player.report(&mut run, 300, 2000, Ready, false),
        Some(Action::Play)
    );
    assert_eq!(player.report(&mut run, 110, 2000, Playing, false), None);

    for expected_rate in [750, 1000] {
        assert_eq!(player.cross(&mut run, 2000), Action::Pause);
        assert_eq!(
            player.report(&mut run, 150, 4180, Paused, false),
            Some(Action::Seek(2000))
        );
        assert_eq!(
            player.report(&mut run, 220, 2000, Paused, true),
            Some(Action::Rate(expected_rate))
        );
        player.rate = expected_rate;
        assert_eq!(player.report(&mut run, 180, 2000, Paused, false), None);
        assert!(run.countdown(player.now).is_some());
        assert_eq!(
            player.report(&mut run, 350, 2000, Paused, false),
            Some(Action::Play)
        );
        let before = run.total;
        assert_eq!(player.report(&mut run, 120, 2000, Playing, false), None);
        assert_eq!(run.total, before + 1);
    }
    assert_eq!(player.cross(&mut run, 2000), Action::Pause);
    assert_eq!(player.report(&mut run, 100, 4000, Paused, false), None);
    assert_eq!(run.total, 3);
    assert_eq!(run.progress(), Some((1000, 1, 1)));
    assert_eq!(run.status, "Training completed.");
}

#[test]
fn stopping_or_losing_the_player_during_a_countdown_cannot_autoplay() {
    let (mut run, mut player) = playing_run();
    run.start(Duration::from_secs(2));
    assert_eq!(
        player.report(&mut run, 200, 2160, Playing, false),
        Some(Action::Pause)
    );
    assert_eq!(
        player.report(&mut run, 200, 2200, Paused, false),
        Some(Action::Seek(2000))
    );
    assert_eq!(player.report(&mut run, 200, 2000, Paused, true), None);
    assert!(run.countdown(player.now).is_some());
    run.cancel_training();
    assert_eq!(player.report(&mut run, 2100, 0, Ready, true), None);
    assert!(run.paused());
    assert_eq!(run.total, 0);

    run.start(Duration::from_secs(10));
    assert_eq!(player.report(&mut run, 200, 2000, Paused, true), None);
    player.now += Duration::from_secs(6);
    assert_eq!(player.poll(&mut run, false, false), None);
    assert!(run.paused());
    assert_eq!(player.report(&mut run, 5000, 2000, Paused, false), None);
}

#[test]
fn a_cued_player_with_blocked_play_waits_for_an_explicit_play_and_never_retries() {
    let mut run = Run::new(MediaLoop { a: 2000, b: 4000 }, 0.0);
    let mut player = Player::new();
    run.start(Duration::ZERO);
    assert_eq!(
        player.report(&mut run, 0, 2000, Ready, false),
        Some(Action::Play)
    );
    assert_eq!(player.poll(&mut run, false, true), None);
    assert!(run.status.contains("Press Play"));
    assert_eq!(player.report(&mut run, 230, 2000, Ready, false), None);
    assert_eq!(run.total, 0);
    assert_eq!(player.report(&mut run, 100, 2010, Playing, false), None);
    assert_eq!(player.cross(&mut run, 2010), Action::Seek(2000));
}

#[test]
fn a_native_rate_change_during_countdown_cancels_the_scheduled_start() {
    let mut player = Player::new();
    let mut run = Run::new(MediaLoop { a: 2000, b: 4000 }, 0.0);
    run.start(Duration::from_secs(1));
    assert_eq!(player.report(&mut run, 0, 2000, Ready, false), None);
    assert!(run.countdown(player.now).is_some());
    player.rate = 750;
    assert_eq!(player.report(&mut run, 250, 2000, Ready, false), None);
    assert!(run.paused());
    assert_eq!(player.report(&mut run, 1000, 2000, Ready, false), None);
}

#[test]
fn mapped_bounds_cover_a_pickup_tempo_changes_alternate_endings_and_partial_measures() {
    let mut song = Song::blank();
    song.measures = vec![song.measures[0].clone(); 4];
    song.measures[0].length_ticks = Some(480);
    song.measures[0].repeat_start = true;
    song.measures[1].repeat_end = Some(2);
    song.measures[1].ending_passes = vec![1];
    song.measures[2].ending_passes = vec![2];
    song.tempos.push(Tempo {
        tick: 240,
        milli_bpm: 60_000,
    });
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Original repeat loop".into(), "M7lc1UVf-VE").unwrap();
    let quick = ReferenceMap::new(&score, &timeline, &recording, None).unwrap();
    assert_eq!(
        order.practice_ticks(&timeline, 0, 480, 3.0),
        Some((2400, 2880))
    );
    let make = |measure, offset_ticks, occurrence, timestamp| SyncMarker {
        id: Uuid::new_v4(),
        position: SyncPosition {
            measure,
            offset_ticks,
            occurrence,
        },
        timestamp: Milliseconds(timestamp),
        score_structure: None,
        description: String::new(),
    };
    recording.synchronization = None;
    recording.sync_markers = vec![
        make(0, 240, 0, 2000),
        make(0, 0, 1, 7000),
        make(2, 0, 0, 8000),
        make(3, 0, 0, 13_000),
    ];
    let advanced = ReferenceMap::new(&score, &timeline, &recording, None).unwrap();
    let range = |map, a, b| MediaLoop::from_score(map, &order, &timeline, (Some(a), Some(b)));
    assert_eq!(
        range(&advanced, 2400, 2880),
        Ok(MediaLoop { a: 7000, b: 8000 })
    );
    assert!(
        range(&advanced, 2400, 2880)
            .unwrap()
            .check_rate(1000)
            .is_err()
    );
    assert!(
        range(&advanced, 2400, 2880)
            .unwrap()
            .check_rate(500)
            .is_ok()
    );
    assert_eq!(
        range(&advanced, 240, 4800),
        Ok(MediaLoop { a: 2000, b: 13_000 })
    );
    assert_eq!(
        range(&advanced, 240, 2880),
        Ok(MediaLoop { a: 2000, b: 8000 })
    );
    assert!(range(&advanced, 0, 2880).is_err());
    assert!(range(&advanced, 2880, order.expanded_end_tick()).is_err());
    assert!(ReferenceMap::new(&score, &timeline, &recording, Some(Milliseconds(12_900))).is_err());
    assert!(range(&quick, 480, 2400).unwrap().check_rate(1250).is_ok());
}

#[test]
#[ignore = "requires an ignored local copy of the private reproduction project"]
fn private_recording_loop_positions() {
    let path =
        std::env::var_os("FRETFORGE_PRIVATE_REFERENCE").expect("Set FRETFORGE_PRIVATE_REFERENCE");
    let project = Project::load(std::path::Path::new(&path)).unwrap();
    let timeline = Timeline::new(&project.song);
    let order = PlaybackMap::expanded(&project.song, &timeline).unwrap();
    let score = SyncScore::new(&project.song, &order);
    let recording = &project.recordings[0];
    let duration = std::env::var("FRETFORGE_PRIVATE_VIDEO_MS")
        .ok()
        .map(|n| Milliseconds(n.parse().unwrap()));
    let map = ReferenceMap::new(&score, &timeline, recording, duration).unwrap();
    for (first, last) in [(21, 23), (117, 121), (254, 258)] {
        let (a, b) = order
            .practice_ticks(
                &timeline,
                timeline.starts()[first - 1],
                timeline.starts()[last],
                0.0,
            )
            .unwrap();
        let result = MediaLoop::from_score(&map, &order, &timeline, (Some(a), Some(b)));
        match result {
            Ok(range) => {
                assert!(range.check_rate(1000).is_ok());
                assert!((range.b as f64 / 1000.0) <= *map.recording_range().end() + 0.001);
                println!(
                    "Measures {first}–{last}: {a}..{b} → {}..{} ms · duration {duration:?}",
                    range.a, range.b
                );
            }
            Err(message) => {
                let saved = ReferenceMap::new(&score, &timeline, recording, None).unwrap();
                let unbounded =
                    MediaLoop::from_score(&saved, &order, &timeline, (Some(a), Some(b))).unwrap();
                assert!(duration.is_some_and(|duration| unbounded.b > duration.0));
                println!(
                    "Measures {first}–{last}: {}..{} ms rejected at duration {duration:?}. {message}",
                    unbounded.a, unbounded.b
                );
            }
        }
    }
}

#[test]
fn play_from_a_does_not_seek_again_when_playback_starts_past_the_cue() {
    // Recorded YouTube behavior: a cue paused at A first reports Playing about 195 ms later.
    let mut run = Run::new(MediaLoop { a: 6000, b: 8000 }, 0.0);
    let mut player = Player::new();
    run.start(Duration::ZERO);
    assert_eq!(
        player.report(&mut run, 0, 6000, Paused, false),
        Some(Action::Play)
    );
    assert_eq!(player.report(&mut run, 8, 6000, Buffering, false), None);
    assert_eq!(player.report(&mut run, 247, 6195, Playing, false), None);
    assert_eq!(run.status, "Loop active.");
    assert!(!run.busy());
    assert_eq!(player.cross(&mut run, 6195), Action::Seek(6000));
    assert_eq!(player.report(&mut run, 274, 6206, Playing, true), None);
    assert_eq!(run.total, 1);
}

#[test]
fn a_failed_command_names_its_cause_and_waits_for_an_explicit_restart() {
    let mut run = Run::new(MediaLoop { a: 2000, b: 4000 }, 0.0);
    let mut player = Player::new();
    assert_eq!(run.failure(), None);
    run.start(Duration::ZERO);
    assert_eq!(
        player.report(&mut run, 0, 3000, Paused, false),
        Some(Action::Seek(2000))
    );
    assert_eq!(player.poll(&mut run, false, true), None);
    assert_eq!(
        run.failure(),
        Some("YouTube did not confirm the seek to A.")
    );
    assert!(run.paused());
    assert_eq!(player.report(&mut run, 250, 3000, Paused, false), None);

    run.start(Duration::ZERO);
    assert_eq!(run.failure(), None);
    assert_eq!(
        player.report(&mut run, 250, 3000, Paused, false),
        Some(Action::Seek(2000))
    );
    assert_eq!(
        player.report(&mut run, 200, 2000, Paused, true),
        Some(Action::Play)
    );
    assert_eq!(player.report(&mut run, 200, 2150, Playing, false), None);
    assert_eq!(run.status, "Loop active.");
    run.pause();
    assert_eq!(run.failure(), None, "a user pause is not a failure");
}
