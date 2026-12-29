//! Plays a note or a chord as it is written.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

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
/// From one note of a scale to the next.
const STEP: Duration = Duration::from_millis(280);

#[derive(Default)]
pub(super) struct Sound {
    preview: Option<Preview>,
    /// Notes that follow one by one, and when the next one is due.
    run: VecDeque<Pitch>,
    due: Option<Instant>,
}

struct Preview {
    audition: Audition,
    instrument: Instrument,
    settings: Settings,
    pitches: std::ops::RangeInclusive<i16>,
    /// The chord in the measure after the last single note.
    chord: Vec<Pitch>,
    /// The measure asked for before the output was ready.
    waiting: Option<(i16, Instant)>,
    stop: Option<Instant>,
}

impl Sound {
    pub fn release(&mut self) {
        self.preview = None;
        self.run.clear();
    }

    /// Plays pitches one after another.
    pub fn play_run(&mut self, track: &Track, mut run: VecDeque<Pitch>, settings: &Settings) {
        if let Some(first) = run.pop_front() {
            self.play(track, &[first], settings);
            self.run = run;
        }
    }

    /// Plays pitches together.
    pub fn play(&mut self, track: &Track, pitches: &[Pitch], settings: &Settings) {
        let now = Instant::now();
        self.run.clear();
        self.due = None;
        let mut settings = settings.clone();
        settings.silent = false;
        let fits = self.preview.as_ref().is_some_and(|preview| {
            preview.instrument == track.instrument
                && preview.settings == settings
                && preview.slot(pitches).is_some()
        });
        if !fits {
            self.preview = Preview::new(track, pitches, settings);
        }
        if let Some(preview) = &mut self.preview
            && let Some(slot) = preview.slot(pitches)
        {
            preview.waiting = Some((slot, now));
            preview.update(now);
        }
    }

    /// Returns whether it needs another update soon.
    pub fn update(&mut self, now: Instant) -> bool {
        let Some(preview) = &mut self.preview else {
            return false;
        };
        if !self.run.is_empty() && preview.waiting.is_none() {
            // The first note may have waited for the output, so time starts when it sounds.
            let due = *self.due.get_or_insert(now + STEP);
            if now >= due
                && let Some(pitch) = self.run.pop_front()
                && let Some(slot) = preview.slot(&[pitch])
            {
                preview.waiting = Some((slot, now));
                self.due = Some((due + STEP).max(now));
            }
        }
        preview.update(now) || !self.run.is_empty()
    }
}

impl Preview {
    /// The measure that holds these pitches.
    fn slot(&self, pitches: &[Pitch]) -> Option<i16> {
        match pitches {
            [pitch] => {
                let at = pitch.0 - self.pitches.start();
                self.pitches.contains(&pitch.0).then_some(at)
            }
            [] => None,
            chord => (self.chord == chord).then_some(self.pitches.end() - self.pitches.start() + 1),
        }
    }

    fn new(track: &Track, pitches: &[Pitch], settings: Settings) -> Option<Self> {
        let open = track.instrument.tuning.as_ref()?;
        let low = open.open_strings().iter().min()?.0;
        let low = low.min(pitches.iter().min()?.0).max(0);
        let high = open.open_strings().iter().max()?.0;
        let high = (high + open.fret_count().min(127) as i16)
            .max(pitches.iter().max()?.0)
            .min(127);
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); usize::try_from(high - low + 2).ok()?];
        let mut source = track.clone();
        source.id = Uuid::new_v4();
        source.mixer.solo = false;
        source.mixer.muted = false;
        source.performance = None;
        source.articulation_spans.clear();
        source.tuplets.clear();
        let chord = if pitches.len() > 1 {
            pitches.to_vec()
        } else {
            Vec::new()
        };
        let single = (low..=high).map(|pitch| vec![Pitch(pitch)]);
        source.events = single
            .chain(Some(chord.clone()).filter(|chord| !chord.is_empty()))
            .enumerate()
            .map(|(measure, pitches)| Event {
                measure: measure as u32,
                voice: 0,
                offset_ticks: 0,
                duration_ticks: 720,
                kind: EventKind::Chord(
                    pitches
                        .into_iter()
                        .map(|pitch| Note {
                            spelling: None,
                            id: Uuid::new_v4(),
                            pitch,
                            fingering: None,
                            velocity: 95,
                            tie_to: None,
                            articulations: Vec::new(),
                        })
                        .collect(),
                ),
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
            chord,
            waiting: None,
            stop: None,
        })
    }

    fn update(&mut self, now: Instant) -> bool {
        self.audition.update(now);
        if let Some((slot, asked)) = self.waiting
            && !self.audition.pending_setup()
        {
            self.waiting = None;
            // A note that is long past would only be confusing.
            if self.audition.synthesized() && now - asked < Duration::from_secs(2) {
                self.audition.pause(now);
                self.audition.seek_seconds(f64::from(slot) * SLOT, now);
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
