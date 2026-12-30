//! Recordings with a known answer: the synth plays a score at a drifting tempo.
use std::sync::Arc;

use fretforge::{
    audio::{
        bank::{BankSet, Preset},
        sequence::Sequence,
        synth::{Command, Renderer, TrackMix},
    },
    music::{Event, EventKind, Instrument, Mixer, Note, Pitch, Song, Tempo, Tick, Track, Tuning},
    transport::Timeline,
};
use uuid::Uuid;

pub const RATE: u32 = 44_100;

/// Repeatable numbers from 0 to 1.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn spread(&mut self, reach: f64) -> f64 {
        (self.roll() * 2.0 - 1.0) * reach
    }
}

/// The same song with a tempo that wanders by up to `drift`, in every measure.
pub fn drifting(song: &Song, drift: f64, dice: &mut Dice) -> Song {
    let mut played = song.clone();
    let timeline = Timeline::new(song);
    let mut tempos = Vec::new();
    let mut pace = 1.0 + dice.spread(drift / 2.0);
    for (measure, &start) in timeline.starts()[..song.measures.len()].iter().enumerate() {
        pace = (pace + dice.spread(drift / 3.0)).clamp(1.0 - drift, 1.0 + drift);
        let end = timeline.starts()[measure + 1];
        let at = |tick: Tick| timeline.position(tick as f64).unwrap().milli_bpm;
        let inside = song.tempos.iter().map(|tempo| tempo.tick);
        let ticks = inside.filter(|tick| *tick > start && *tick < end);
        for tick in std::iter::once(start).chain(ticks) {
            let milli_bpm = (f64::from(at(tick)) * pace) as u32;
            tempos.push(Tempo { tick, milli_bpm });
        }
    }
    played.tempos = tempos;
    played
}

pub struct Played {
    pub pcm: Vec<f32>,
    /// The true start of each measure in playback order, then the end of the score.
    pub bars: Vec<f64>,
}

/// Plays a song into memory.
pub fn play(song: &Song, banks: &Arc<BankSet>, guitar: u8) -> Played {
    let sequence = Arc::new(Sequence::new(song).unwrap());
    let tracks: Vec<_> = song
        .tracks
        .iter()
        .map(|track| TrackMix {
            mixer: (&track.mixer).into(),
            preset: Preset::for_track(track, guitar),
        })
        .collect();
    let mut engine =
        Renderer::with_banks(sequence.clone(), banks.clone(), RATE, &tracks, 0.65).unwrap();
    engine.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let frames = (sequence.end_seconds() * f64::from(RATE)) as usize;
    let mut pcm = Vec::with_capacity(frames);
    while pcm.len() < frames {
        engine.render(1024.min(frames - pcm.len()), |left, right| {
            pcm.push((left + right) * 0.5);
        });
    }
    let mut bars: Vec<_> = sequence
        .order
        .occurrences()
        .iter()
        .map(|o| o.seconds)
        .collect();
    bars.push(sequence.end_seconds());
    Played { pcm, bars }
}

impl Played {
    /// Puts other sound first, as in a video with an introduction.
    pub fn lead(&mut self, seconds: f64, dice: &mut Dice) {
        let count = (seconds * f64::from(RATE)) as usize;
        let noise = (0..count).map(|_| dice.spread(0.002) as f32);
        self.pcm.splice(0..0, noise);
        let seconds = count as f64 / f64::from(RATE);
        self.bars.iter_mut().for_each(|bar| *bar += seconds);
    }

    /// Plays some measures twice, as on a live recording. The second time counts.
    pub fn repeat(&mut self, from: usize, to: usize) {
        let at = |bar: usize| (self.bars[bar] * f64::from(RATE)) as usize;
        let again = self.pcm[at(from)..at(to)].to_vec();
        let start = at(from);
        self.pcm.splice(start..start, again);
        let longer = self.bars[to] - self.bars[from];
        self.bars[from..].iter_mut().for_each(|bar| *bar += longer);
    }

    /// Leaves out some measures. They have no true time any more.
    pub fn cut(&mut self, from: usize, to: usize) {
        let at = |bar: usize| (self.bars[bar] * f64::from(RATE)) as usize;
        self.pcm.drain(at(from)..at(to));
        let shorter = self.bars[to] - self.bars[from];
        self.bars[from..to].fill(f64::NAN);
        self.bars[to..].iter_mut().for_each(|bar| *bar -= shorter);
    }

    /// Plays faster and higher, or slower and lower, like a tape.
    pub fn detune(&mut self, semitones: f64) {
        let factor = (semitones / 12.0).exp2();
        let count = (self.pcm.len() as f64 / factor) as usize;
        self.pcm = (0..count)
            .map(|i| {
                let at = i as f64 * factor;
                let (index, part) = (at as usize, at.fract() as f32);
                let next = self.pcm.get(index + 1).copied().unwrap_or(0.0);
                self.pcm[index] * (1.0 - part) + next * part
            })
            .collect();
        self.bars.iter_mut().for_each(|bar| *bar /= factor);
    }

    /// Buries the notes of some measures under others, as distorted guitars and cymbals do.
    pub fn bury(&mut self, from: usize, to: usize, dice: &mut Dice) {
        let at = |bar: usize| (self.bars[bar] * f64::from(RATE)) as usize;
        let range = at(from)..at(to);
        let part = &self.pcm[range.clone()];
        let power = part.iter().map(|v| v * v).sum::<f32>() / part.len().max(1) as f32;
        let level = power.sqrt() * 8.0;
        // Other notes every three seconds.
        for piece in self.pcm[range].chunks_mut(RATE as usize * 3) {
            let keys: Vec<f64> = (0..5)
                .map(|_| 45.0 + (dice.roll() * 30.0).floor())
                .collect();
            for (i, value) in piece.iter_mut().enumerate() {
                let time = i as f64 / f64::from(RATE);
                let sum: f64 = keys
                    .iter()
                    .map(|key| 440.0 * ((key - 69.0) / 12.0).exp2())
                    .map(|hertz| (time * hertz * std::f64::consts::TAU).sin())
                    .sum();
                *value += level * sum as f32;
            }
        }
    }

    /// Heavy distortion of the whole mix, an echoing room and steady noise.
    pub fn roughen(&mut self, dice: &mut Dice) {
        let peak = self.pcm.iter().fold(0.01_f32, |top, v| top.max(v.abs()));
        let echoes = [(0.031, 0.5_f32), (0.067, 0.4), (0.113, 0.3), (0.19, 0.2)];
        let dry: Vec<f32> = self.pcm.iter().map(|v| (v / peak * 6.0).tanh()).collect();
        for (i, value) in self.pcm.iter_mut().enumerate() {
            *value = dry[i] * 0.4 + dice.spread(0.03) as f32;
            for (delay, level) in echoes {
                let back = (delay * f64::from(RATE)) as usize;
                if i >= back {
                    *value += dry[i - back] * level * 0.3;
                }
            }
        }
    }
}

fn track(name: &str, preset: &str, tuning: Option<&[i16]>, events: Vec<Event>) -> Track {
    let tuning = tuning.map(|open| Tuning::new(open.iter().map(|p| Pitch(*p)).collect(), 24));
    Track {
        id: Uuid::new_v4(),
        name: name.into(),
        instrument: Instrument {
            sound: None,
            name: name.into(),
            preset: Some(preset.into()),
            library: None,
            tuning: tuning.map(Result::unwrap),
        },
        mixer: Mixer::default(),
        events,
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    }
}

fn event(measure: usize, step: u32, steps: u32, pitches: &[i16], velocity: u8) -> Event {
    let note = |pitch: &i16| Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch: Pitch(*pitch),
        velocity,
        fingering: None,
        tie_to: None,
        articulations: Vec::new(),
    };
    Event {
        measure: measure as u32,
        voice: 0,
        offset_ticks: step * 240,
        duration_ticks: steps * 240,
        kind: if pitches.is_empty() {
            EventKind::Rest
        } else {
            EventKind::Chord(pitches.iter().map(note).collect())
        },
    }
}

/// An original three-minute band piece. Its verses and choruses repeat, so a careless match
/// takes one for the other.
pub fn band() -> Song {
    let mut song = Song::blank();
    let intro = [0, 0, 3, 5];
    let verse = [0, 0, 5, 3, 0, 0, 7, 5];
    let chorus = [5, 7, 8, 3, 5, 7, 0, 0];
    let bridge = [8, 8, 10, 10, 1, 1, 7, 7];
    let mut roots: Vec<(char, i16)> = Vec::new();
    let mut add = |kind: char, part: &[i16]| roots.extend(part.iter().map(|root| (kind, *root)));
    add('i', &intro);
    for _ in 0..2 {
        add('v', &verse);
        add('v', &verse);
        add('c', &chorus);
    }
    add('b', &bridge);
    add('v', &verse);
    add('c', &chorus);
    add('c', &chorus);
    add('i', &intro);
    song.measures = vec![song.measures[0].clone(); roots.len()];
    song.tempos = vec![Tempo {
        tick: 0,
        milli_bpm: 104_000,
    }];
    let mut dice = Dice(7);
    let [mut guitar, mut lead, mut bass, mut drums] = [(); 4].map(|()| Vec::new());
    for (m, &(kind, root)) in roots.iter().enumerate() {
        let power = [40 + root, 47 + root, 52 + root];
        let rhythm: &[(u32, u32)] = match kind {
            'v' => &[(0, 1), (1, 1), (2, 1), (3, 2), (5, 1), (6, 2)],
            'c' => &[(0, 3), (3, 3), (6, 2)],
            'b' => &[(0, 8)],
            _ => &[(0, 4), (4, 4)],
        };
        for &(step, steps) in rhythm {
            guitar.push(event(m, step, steps, &power, 96));
        }
        let scale = [0, 3, 5, 7, 10, 12];
        for step in (0..8).step_by(2) {
            let rest = kind == 'i' || (kind == 'v' && dice.roll() < 0.4);
            let pitch = 64 + root % 5 + scale[(dice.roll() * 6.0) as usize];
            let pitches: &[i16] = if rest { &[] } else { &[pitch] };
            lead.push(event(m, step, 2, pitches, 88));
        }
        for step in 0..8 {
            bass.push(event(m, step, 1, &[28 + root], 90));
            let mut hits = vec![42];
            hits.extend(match step {
                0 | 5 => Some(36),
                2 | 6 => Some(38),
                _ => None,
            });
            if kind != 'i' || step % 2 == 0 {
                drums.push(event(m, step, 1, &hits, 92));
            } else {
                drums.push(event(m, step, 1, &[], 92));
            }
        }
    }
    let standard: &[i16] = &[40, 45, 50, 55, 59, 64];
    song.tracks = vec![
        track("Guitar", "gm:0:30", Some(standard), guitar),
        track("Lead", "gm:0:29", Some(standard), lead),
        track("Bass", "gm:0:33", Some(&[28, 33, 38, 43]), bass),
        track("Drums", "gm:128:0", None, drums),
    ];
    song
}
