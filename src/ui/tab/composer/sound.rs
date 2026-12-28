//! Plays a note as it is written.
use std::time::{Duration, Instant};

use fretforge::{
    audio::device::Settings,
    music::{Event, EventKind, Instrument, Note, Pitch, Song, Track},
    transport::State,
};
use uuid::Uuid;

use crate::ui::audition::Audition;

/// Each note has its own two-second measure, so any pitch is one seek away.
const SLOT: f64 = 2.0;
const HEARD: Duration = Duration::from_millis(900);

#[derive(Default)]
pub(super) struct Sound {
    preview: Option<Preview>,
}

struct Preview {
    audition: Audition,
    instrument: Instrument,
    settings: Settings,
    pitches: std::ops::RangeInclusive<i16>,
    /// A note asked for before the output was ready.
    waiting: Option<(Pitch, Instant)>,
    stop: Option<Instant>,
}

impl Sound {
    pub fn release(&mut self) {
        self.preview = None;
    }

    pub fn play(&mut self, track: &Track, pitch: Pitch, settings: &Settings) {
        let now = Instant::now();
        let mut settings = settings.clone();
        settings.silent = false;
        let fits = self.preview.as_ref().is_some_and(|preview| {
            preview.instrument == track.instrument
                && preview.settings == settings
                && preview.pitches.contains(&pitch.0)
        });
        if !fits {
            self.preview = Preview::new(track, pitch, settings);
        }
        if let Some(preview) = &mut self.preview {
            preview.waiting = Some((pitch, now));
            preview.update(now);
        }
    }

    /// Returns whether it needs another update soon.
    pub fn update(&mut self, now: Instant) -> bool {
        self.preview
            .as_mut()
            .is_some_and(|preview| preview.update(now))
    }
}

impl Preview {
    fn new(track: &Track, pitch: Pitch, settings: Settings) -> Option<Self> {
        let open = track.instrument.tuning.as_ref()?;
        let low = open.open_strings().iter().min()?.0.min(pitch.0).max(0);
        let high = open.open_strings().iter().max()?.0;
        let high = (high + open.fret_count().min(127) as i16)
            .max(pitch.0)
            .min(127);
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); usize::try_from(high - low + 1).ok()?];
        let mut source = track.clone();
        source.id = Uuid::new_v4();
        source.mixer.solo = false;
        source.mixer.muted = false;
        source.performance = None;
        source.articulation_spans.clear();
        source.tuplets.clear();
        source.events = (low..=high)
            .enumerate()
            .map(|(measure, pitch)| Event {
                measure: measure as u32,
                voice: 0,
                offset_ticks: 0,
                duration_ticks: 720,
                kind: EventKind::Chord(vec![Note {
                    id: Uuid::new_v4(),
                    pitch: Pitch(pitch),
                    fingering: None,
                    velocity: 95,
                    tie_to: None,
                    articulations: Vec::new(),
                }]),
            })
            .collect();
        song.tracks.push(source);
        let mut audition = Audition::default();
        audition.set_preview_song(&song, settings.clone());
        Some(Self {
            audition,
            instrument: track.instrument.clone(),
            settings,
            pitches: low..=high,
            waiting: None,
            stop: None,
        })
    }

    fn update(&mut self, now: Instant) -> bool {
        self.audition.update(now);
        if let Some((pitch, asked)) = self.waiting
            && !self.audition.pending_setup()
        {
            self.waiting = None;
            // A note that is long past would only be confusing.
            if self.audition.synthesized() && now - asked < Duration::from_secs(2) {
                self.audition.pause(now);
                let slot = f64::from(pitch.0 - self.pitches.start());
                self.audition.seek_seconds(slot * SLOT, now);
                self.audition.play(now);
                self.stop = Some(now + HEARD);
            }
        }
        if self.stop.is_some_and(|stop| now >= stop) {
            self.audition.pause(now);
            self.stop = None;
        }
        self.waiting.is_some() || self.stop.is_some() || self.audition.state() == State::Playing
    }
}
