//! Scores automatic fingerings with measures that are independent of the solver's own costs.
//!
//! Passages are original (CC0-1.0) and written with the positions a player would normally use.
//! Those positions only provide a comparison. The solver never sees them.
use std::{
    collections::{BTreeMap, HashMap},
    time::Instant,
};

use fretforge::{
    arrangement::{self, Mode, Target},
    audio::sequence::Sequence,
    music::{
        Articulation, BendKind, Event, EventKind, Fingering, Instrument, InstrumentPreset, Note,
        PitchCurve, PitchPoint, Song, Tick, Track, TransitionTechnique, Tuning,
    },
    project::Project,
    transport::Timeline,
};
use uuid::Uuid;

#[path = "fixtures/midi_study.rs"]
mod midi_study;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const E16: u32 = 120;
const E8: u32 = 240;
const Q: u32 = 480;

/// Notes are `string:fret`, numbered from the thinnest string. `+` joins a chord and `-` rests.
/// Suffixes: `m` palm mute, `r` let ring, `b` bend, `h` hammer-on or pull-off to the next note,
/// `s` slide to the next note.
struct Passage {
    name: &'static str,
    instrument: InstrumentPreset,
    drop: bool,
    bpm: u32,
    step: u32,
    tab: &'static str,
}

const fn six(name: &'static str, bpm: u32, step: u32, tab: &'static str) -> Passage {
    Passage {
        name,
        instrument: InstrumentPreset::Guitar6,
        drop: false,
        bpm,
        step,
        tab,
    }
}

const PASSAGES: &[Passage] = &[
    six(
        "open chords",
        100,
        Q,
        "6:3+5:2+4:0+3:0+2:0+1:3 5:3+4:2+3:0+2:1+1:0 4:0+3:2+2:3+1:2 6:0+5:2+4:2+3:0+2:0+1:0 5:0+4:2+3:2+2:1+1:0 5:3+4:2+3:0+2:1+1:0 4:0+3:2+2:3+1:2 6:3+5:2+4:0+3:0+2:0+1:3",
    ),
    six(
        "barre chords",
        110,
        Q,
        "6:1+5:3+4:3+3:2+2:1+1:1 5:2+4:4+3:4+2:3+1:2 5:4+4:6+3:6+2:5+1:4 6:5+5:7+4:7+3:6+2:5+1:5 6:3+5:5+4:5+3:3+2:3+1:3 5:3+4:5+3:5+2:5+1:3",
    ),
    six(
        "pentatonic lick",
        120,
        E16,
        "4:5 4:3 5:5 4:3 4:5 3:3 3:5 3:3 4:5 3:3 3:5 2:3 2:6 2:3 3:5 3:3 1:3 1:6 1:3 2:6 2:3 3:5 3:3 4:5 3:5 3:3 4:5 4:3 5:5 5:3 6:6 6:3",
    ),
    six(
        "three-octave scale",
        130,
        E16,
        "6:3 6:5 6:7 5:3 5:5 5:7 4:4 4:5 4:7 3:4 3:5 3:7 2:5 2:7 2:8 1:5 1:7 1:8 1:7 1:5 2:8 2:7 2:5 3:7 3:5 3:4 4:7 4:5 4:4 5:7 5:5 5:3",
    ),
    six(
        "high solo",
        140,
        E16,
        "3:14 2:12 2:15 1:12 1:15 1:12 2:15 2:12 3:14 3:12 4:14 3:12 3:14 2:12 2:15 1:12 1:17 1:15 1:12 2:15 1:12 2:15 2:12 3:14 2:12 3:14 3:12 4:14 4:12 5:14 5:12 6:12",
    ),
    six(
        "arpeggio sweeps",
        120,
        E16,
        "5:15 4:14 3:14 2:13 1:12 1:17 1:12 2:13 3:14 4:14 5:15 - 5:12 4:10 3:9 2:10 1:8 1:12 1:8 2:10 3:9 4:10 5:12 -",
    ),
    six(
        "ringing chord picking",
        90,
        E8,
        "5:3r 4:2r 3:0r 2:1r 1:0r 2:1r 3:0r 4:2r 5:0r 4:2r 3:2r 2:1r 1:0r 2:1r 3:2r 4:2r 6:3r 5:2r 4:0r 3:0r 2:0r 1:3r 2:0r 3:0r",
    ),
    six(
        "fast power chords",
        160,
        E8,
        "6:5+5:7+4:7 6:5+5:7+4:7 6:8+5:10+4:10 6:7+5:9+4:9 6:5+5:7+4:7 6:3+5:5+4:5 6:5+5:7+4:7 5:5+4:7+3:7 5:3+4:5+3:5 6:3+5:5+4:5 6:1+5:3+4:3 6:3+5:5+4:5",
    ),
    six(
        "legato and slides",
        120,
        E16,
        "3:7h 3:9h 3:7 4:9 3:7s 3:9 2:7h 2:10h 2:7 3:9 3:7 4:9 4:7s 4:9 3:7 3:9b 2:10 2:7 3:9b 3:7 4:9 3:7h 3:9 -",
    ),
    six(
        "thirds",
        110,
        E8,
        "2:5+1:3 2:6+1:5 2:8+1:7 2:10+1:8 2:12+1:10 2:10+1:8 2:8+1:7 2:6+1:5 3:5+2:3 3:7+2:5 3:9+2:6 3:7+2:5",
    ),
    six(
        "low riff, rest, high reply",
        130,
        E16,
        "6:0 6:3 6:5 6:0 5:2 5:0 6:3 6:0 - - - - 3:14 2:12 2:15 1:12 1:15 1:12 2:15 2:12 - - - - 6:0 6:3 6:5 6:0 5:2 5:0 6:3 6:0",
    ),
    Passage {
        name: "seven-string chugs",
        instrument: InstrumentPreset::Guitar7,
        drop: false,
        bpm: 150,
        step: E16,
        tab: "7:0m 7:0m 7:3+6:5 7:0m 7:0m 7:0m 7:5+6:7 7:0m 6:0m 6:0m 7:0m 7:0m 7:1+6:3 7:0m 7:6+6:8 7:5+6:7 7:0m 7:0m 6:3m 7:0m 6:2m 7:0m 6:0m 7:3m 7:0m 7:0m 6:0m 5:0m 5:2 5:3 4:2 4:4",
    },
    Passage {
        name: "drop-tuned riff",
        instrument: InstrumentPreset::Guitar7,
        drop: true,
        bpm: 140,
        step: E16,
        tab: "7:0m 7:0m 7:0+6:0+5:0 7:0m 7:3+6:3+5:3 7:0m 7:5+6:5+5:5 7:0m 7:0m 7:7+6:7+5:7 7:0m 7:0m 7:8+6:8+5:8 7:7+6:7+5:7 7:5+6:5+5:5 7:3+6:3+5:3",
    },
    Passage {
        name: "bass line",
        instrument: InstrumentPreset::Bass4,
        drop: false,
        bpm: 100,
        step: E8,
        tab: "3:3 3:3 2:2 2:5 4:3 4:3 3:2 3:5 4:1 4:1 3:0 3:3 4:3 3:2 3:3 2:0 4:0 3:2 3:0 4:3 4:5 3:3 3:5 2:5",
    },
];

fn build(passage: &Passage) -> Result<(Project, BTreeMap<Uuid, Fingering>)> {
    let tuning = passage.instrument.tuning(passage.drop);
    let strings = tuning.open_strings().len() as u32;
    let mut song = Song::blank();
    song.title = passage.name.into();
    song.tempos[0].milli_bpm = passage.bpm * 1000;
    let bar = song.measures[0].meter.measure_ticks().unwrap();
    let mut events = Vec::new();
    let mut written = BTreeMap::new();
    let mut links = Vec::new();
    let mut waiting: Option<(usize, TransitionTechnique)> = None;
    for (index, token) in passage.tab.split_whitespace().enumerate() {
        let tick = index as u32 * passage.step;
        let mut notes = Vec::new();
        for part in token.split('+').filter(|part| *part != "-") {
            let (string, rest) = part.split_once(':').ok_or("missing string")?;
            let digits = rest.trim_end_matches(|c: char| c.is_alphabetic());
            let fingering = Fingering {
                string: strings - string.parse::<u32>()?,
                fret: digits.parse()?,
            };
            let mut note = Note {
                spelling: None,
                id: Uuid::from_u128(1000 + written.len() as u128),
                pitch: tuning.pitch_at(fingering)?,
                // Playback uses this to end ringing notes. The solver ignores it.
                fingering: Some(fingering),
                velocity: 90,
                tie_to: None,
                articulations: Vec::new(),
            };
            if let Some((event, technique)) = waiting.take() {
                links.push((event, technique, note.id));
            }
            match &rest[digits.len()..] {
                "" => {}
                "m" => note.articulations.push(Articulation::PalmMute),
                "r" => note.articulations.push(Articulation::LetRing),
                "b" => note.articulations.push(Articulation::StringBend {
                    kind: BendKind::Bend,
                    curve: PitchCurve(vec![
                        PitchPoint {
                            offset_ticks: 0,
                            cents: 0,
                        },
                        PitchPoint {
                            offset_ticks: Tick::from(passage.step / 2),
                            cents: 200,
                        },
                    ]),
                }),
                "h" => waiting = Some((index, TransitionTechnique::HammerOn)),
                "s" => waiting = Some((index, TransitionTechnique::ShiftSlide)),
                other => return Err(format!("unknown mark {other}").into()),
            }
            written.insert(note.id, fingering);
            notes.push(note);
        }
        events.push(Event {
            measure: tick / bar,
            voice: 0,
            offset_ticks: tick % bar,
            duration_ticks: passage.step,
            kind: if notes.is_empty() {
                EventKind::Rest
            } else {
                EventKind::Chord(notes)
            },
        });
    }
    for (event, technique, target) in links {
        let EventKind::Chord(next) = events[event + 1].kind.clone() else {
            return Err("a link needs a following note".into());
        };
        let EventKind::Chord(notes) = &mut events[event].kind else {
            unreachable!()
        };
        // Down to a lower fret is a pull-off.
        let technique =
            if technique == TransitionTechnique::HammerOn && next[0].pitch < notes[0].pitch {
                TransitionTechnique::PullOff
            } else {
                technique
            };
        notes[0]
            .articulations
            .push(Articulation::Transition { technique, target });
    }
    let bars = (events.len() as u32 * passage.step).div_ceil(bar).max(1);
    song.measures = vec![song.measures[0].clone(); bars as usize];
    let instrument = Instrument {
        library: None,
        name: passage.instrument.label().into(),
        preset: Some("gm:0:27".into()),
        sound: None,
        tuning: Some(tuning),
    };
    song.tracks.push(Track {
        id: Uuid::from_u128(1),
        name: "Study".into(),
        instrument,
        mixer: Default::default(),
        events,
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    });
    let project = Project::new(song);
    project.validate()?;
    Ok((project, written))
}

#[derive(Default, Clone, Copy, Debug)]
struct Score {
    notes: usize,
    missing: usize,
    /// Distance the hand moves along the neck, in millimetres.
    travel: f64,
    /// Moves of three frets or more that must be faster than 25 frets a second.
    rushed: usize,
    /// Onsets whose held notes need more than four fingers or an unreasonable stretch.
    unholdable: usize,
    /// Bends on open strings and linked notes on two strings.
    broken: usize,
}

impl Score {
    fn add(&mut self, other: Self) {
        self.notes += other.notes;
        self.missing += other.missing;
        self.travel += other.travel;
        self.rushed += other.rushed;
        self.unholdable += other.unholdable;
        self.broken += other.broken;
    }
}

fn along(fret: f64, scale: f64) -> f64 {
    scale * (1.0 - 2f64.powf(-fret / 12.0))
}

/// Tries every barre: one finger flat across neighboring strings that all sound at or above it.
fn fingers(held: &BTreeMap<u32, u16>) -> usize {
    let fretted: Vec<_> = held.iter().filter(|(_, f)| **f > 0).collect();
    let mut best = fretted.len();
    let mut frets: Vec<_> = fretted.iter().map(|(_, f)| **f).collect();
    frets.sort_unstable();
    frets.dedup();
    let mut saved = 0;
    for fret in frets {
        let on: Vec<_> = fretted.iter().filter(|(_, f)| **f == fret).collect();
        let (low, high) = (*on[0].0, *on[on.len() - 1].0);
        if held.range(low..=high).all(|(_, f)| *f >= fret) {
            saved += on.len() - 1;
        }
    }
    best -= saved;
    best
}

fn score(
    song: &Song,
    track: &Track,
    tuning: &Tuning,
    positions: &BTreeMap<Uuid, Fingering>,
) -> Result<Score> {
    let scale = if tuning.open_strings().len() <= 5 && tuning.open_strings()[0].0 < 35 {
        864.0
    } else {
        648.0
    };
    let mut one = song.clone();
    one.tracks = vec![track.clone()];
    let sequence = Sequence::new(&one)?;
    let timeline = Timeline::new(song);
    // Repeats are played in full, so each onset takes its time from the measure as it is heard.
    let order = sequence.order.occurrences();
    let seconds = |tick: Tick| {
        let at = &order[order.partition_point(|o| o.expanded_start <= tick) - 1];
        let written = at.written_start + tick - at.expanded_start;
        at.seconds + timeline.seconds_at(written as f64) - at.written_seconds
    };
    let mut result = Score::default();
    let mut notes: Vec<(Tick, Tick, Fingering)> = Vec::new();
    for note in &sequence.notes {
        result.notes += 1;
        match positions.get(&note.source_note) {
            Some(position) => notes.push((note.on_tick, note.sounding_end_tick, *position)),
            None => result.missing += 1,
        }
    }
    notes.sort_by_key(|&(on, end, f)| (on, end, f.string));
    let mut hand: Option<(f64, Tick, Tick)> = None;
    let mut index = 0;
    while index < notes.len() {
        let start = notes[index].0;
        let count = notes[index..].partition_point(|n| n.0 <= start + 20);
        let held: BTreeMap<u32, u16> = notes[..index + count]
            .iter()
            .filter(|n| n.0 >= start || n.1 > start + 20)
            .map(|n| (n.2.string, n.2.fret))
            .collect();
        let frets = held.values().copied().filter(|f| *f > 0);
        let struck = notes[index..index + count].iter().any(|n| n.2.fret > 0);
        let end = notes[index..index + count].iter().map(|n| n.1).max();
        if let (true, Some(low), Some(high)) = (struck, frets.clone().min(), frets.max()) {
            let (low, high) = (f64::from(low), f64::from(high));
            let reach = along(high, scale) - along(low, scale);
            result.unholdable += usize::from(fingers(&held) > 4 || reach > scale * 0.2);
            let place = match hand {
                // Four frets sit under the hand. It moves no further than it has to.
                Some((at, struck, _)) => {
                    let to = if high - low > 3.0 {
                        low
                    } else {
                        at.clamp(high - 3.0, low)
                    };
                    let time = seconds(start) - seconds(struck);
                    result.travel += (along(to, scale) - along(at, scale)).abs();
                    result.rushed +=
                        usize::from((to - at).abs() >= 3.0 && (to - at).abs() > 25.0 * time);
                    to
                }
                None => low,
            };
            hand = Some((place, start, end.unwrap()));
        }
        index += count;
    }
    for event in &track.events {
        let EventKind::Chord(notes) = &event.kind else {
            continue;
        };
        for note in notes {
            let position = positions.get(&note.id);
            for mark in &note.articulations {
                result.broken += usize::from(match mark {
                    Articulation::StringBend { .. } | Articulation::Bend { .. } => {
                        position.is_some_and(|p| p.fret == 0)
                    }
                    Articulation::Transition { target, .. } => {
                        match (position, positions.get(target)) {
                            (Some(a), Some(b)) => a.string != b.string,
                            _ => false,
                        }
                    }
                    _ => false,
                });
            }
        }
    }
    Ok(result)
}

fn target(profile: InstrumentPreset, tuning: Tuning) -> Target {
    Target {
        title: "Study".into(),
        tuning,
        capo: 0,
        profile,
        preferred_span: 4,
    }
}

fn describe(s: &Score) -> String {
    format!(
        "missing {:>3}  travel {:>6.0} mm  rushed {:>3}  unholdable {:>3}  broken {:>2}",
        s.missing, s.travel, s.rushed, s.unholdable, s.broken
    )
}

fn draw(track: &Track, strings: usize, positions: &BTreeMap<Uuid, Fingering>) -> String {
    let mut rows = vec![String::new(); strings];
    for event in &track.events {
        let mut cells = HashMap::new();
        if let EventKind::Chord(notes) = &event.kind {
            for f in notes.iter().filter_map(|n| positions.get(&n.id)) {
                cells.insert(f.string as usize, f.fret.to_string());
            }
        }
        let width = cells.values().map(String::len).max().unwrap_or(1) + 1;
        for (string, row) in rows.iter_mut().enumerate() {
            row.push_str(&format!(
                "{:-<width$}",
                cells.get(&string).cloned().unwrap_or_default()
            ));
        }
    }
    rows.reverse();
    rows.join("\n")
}

/// Keyboard-like parts with overlapping voices, which do not always fit a guitar.
fn generated() -> Result<Project> {
    let mut tracks = Vec::new();
    for (voices, seed) in [(1u32, 7u32), (2, 11), (3, 23)] {
        let mut state = seed;
        let mut random = |limit: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) % limit
        };
        let mut events: Vec<(u32, [u8; 3])> = Vec::new();
        for voice in 0..voices {
            let mut key = 45 + voice * 11;
            let mut tick = 0;
            while tick < 480 * 4 * 40 {
                key = (key + random(9))
                    .saturating_sub(4)
                    .clamp(41 + voice * 8, 60 + voice * 8);
                let length = [120, 240, 240, 480][random(4) as usize];
                events.push((tick, [0x90, key as u8, 90]));
                events.push((tick + length - 10, [0x80, key as u8, 0]));
                tick += length;
            }
        }
        events.sort_by_key(|(tick, data)| (*tick, data[0]));
        let events: Vec<_> = events.iter().map(|(t, d)| (*t, &d[..])).collect();
        tracks.push(midi_study::track(&events, 480 * 4 * 41));
    }
    Ok(fretforge::import::import(&midi_study::smf(1, 480, &tracks), None)?.project)
}

#[test]
#[ignore = "prints a comparison"]
fn report_fingering_quality() -> Result {
    let show = std::env::var_os("SHOW_TABS").is_some();
    let (mut total, mut human_total) = (Score::default(), Score::default());
    let (mut same, mut all) = (0, 0);
    for passage in PASSAGES {
        let (project, written) = build(passage)?;
        let track = &project.song.tracks[0];
        let tuning = passage.instrument.tuning(passage.drop);
        let result = arrangement::convert(
            &project.song,
            track.id,
            None,
            target(passage.instrument, tuning.clone()),
            Mode::PreservePitch,
        )?;
        let chosen = &result.arrangement.fingerings;
        let auto = score(&project.song, track, &tuning, chosen)?;
        let human = score(&project.song, track, &tuning, &written)?;
        let matched = written
            .iter()
            .filter(|(id, f)| chosen.get(id) == Some(f))
            .count();
        println!(
            "{:<28} auto  {}  same as player {matched}/{}",
            passage.name,
            describe(&auto),
            written.len()
        );
        println!("{:<28} player {}", "", describe(&human));
        if show {
            let strings = tuning.open_strings().len();
            println!("AUTO\n{}", draw(track, strings, chosen));
            println!("PLAYER\n{}\n", draw(track, strings, &written));
        }
        total.add(auto);
        human_total.add(human);
        same += matched;
        all += written.len();
    }
    println!(
        "PASSAGES auto  {}  same {same}/{all}\n         player {}",
        describe(&total),
        describe(&human_total)
    );

    let mut files = vec![(
        "quarter deck".to_owned(),
        fretforge::import::import(&midi_study::quarter_deck(), None)?.project,
    )];
    for path in [
        "tests/fixtures/switchyard-study.ffsong",
        "tests/fixtures/harbor-gp7.gp",
        "tests/fixtures/breakwater-gp8.gp",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let project = if path.extension().is_some_and(|e| e == "ffsong") {
            Project::load(&path)?
        } else {
            fretforge::import::load(&path)?.project
        };
        files.push((project.song.title.clone(), project));
    }
    for path in std::env::var("EXTRA_SONGS")
        .iter()
        .flat_map(|v| v.split(';'))
    {
        files.push((
            "extra".into(),
            fretforge::import::load(std::path::Path::new(path))?.project,
        ));
    }
    files.push(("generated parts".into(), generated()?));
    let mut total = Score::default();
    for (name, project) in &files {
        for track in &project.song.tracks {
            for profile in [InstrumentPreset::Guitar6, InstrumentPreset::Guitar7] {
                let tuning = profile.tuning(false);
                let started = Instant::now();
                let Ok(result) = arrangement::convert(
                    &project.song,
                    track.id,
                    None,
                    target(profile, tuning.clone()),
                    Mode::PreservePitch,
                ) else {
                    continue;
                };
                let elapsed = started.elapsed();
                let auto = score(
                    &project.song,
                    track,
                    &tuning,
                    &result.arrangement.fingerings,
                )?;
                // Compare with the written positions where the instrument is the same.
                let mut authored = BTreeMap::new();
                for event in &track.events {
                    if let EventKind::Chord(notes) = &event.kind {
                        authored.extend(notes.iter().filter_map(|n| Some((n.id, n.fingering?))));
                    }
                }
                if show && track.instrument.tuning.as_ref() == Some(&tuning) && authored.len() > 9 {
                    let same = authored
                        .iter()
                        .filter(|(id, f)| result.arrangement.fingerings.get(id) == Some(f))
                        .count();
                    println!(
                        "WRITTEN {name} / {}: {}  same {same}/{}",
                        track.name,
                        describe(&score(&project.song, track, &tuning, &authored)?),
                        authored.len()
                    );
                    println!(
                        "AUTO\n{}",
                        draw(
                            track,
                            tuning.open_strings().len(),
                            &result.arrangement.fingerings
                        )
                    );
                    println!(
                        "WAS\n{}",
                        draw(track, tuning.open_strings().len(), &authored)
                    );
                }
                println!(
                    "{:<44} {:>5} notes  {}  {elapsed:.1?}",
                    format!("{name} / {} / {}", track.name, profile.label()),
                    auto.notes,
                    describe(&auto)
                );
                total.add(auto);
            }
        }
    }
    println!("FILES {} notes  {}", total.notes, describe(&total));
    Ok(())
}

/// Arranges the first track and checks that the project with the result could be saved.
fn arrange(project: &Project, profile: InstrumentPreset, tuning: &Tuning) -> Result<Score> {
    let track = &project.song.tracks[0];
    let result = arrangement::convert(
        &project.song,
        track.id,
        None,
        target(profile, tuning.clone()),
        Mode::PreservePitch,
    )?;
    let positions = result.arrangement.fingerings.clone();
    let mut saved = project.clone();
    saved.arrangements.push(result.arrangement);
    saved.validate()?;
    assert_eq!(saved.song, project.song);
    score(&project.song, track, tuning, &positions)
}

#[test]
fn familiar_passages_are_playable() -> Result {
    let mut travel = 0.0;
    for passage in PASSAGES {
        let (project, _) = build(passage)?;
        let tuning = passage.instrument.tuning(passage.drop);
        let result = arrange(&project, passage.instrument, &tuning)?;
        assert_eq!(
            (
                result.missing,
                result.rushed,
                result.unholdable,
                result.broken
            ),
            (0, 0, 0, 0),
            "{}: {result:?}",
            passage.name
        );
        travel += result.travel;
    }
    // The planner before phrases were considered needed 2953 mm. A player's own choice is 2749.
    assert!(travel < 2200.0, "the hand travels {travel} mm");
    Ok(())
}

#[test]
fn crowded_parts_stay_valid_and_keep_their_notes() -> Result {
    let project = generated()?;
    // The first solver left 215 and 52 of these notes without a position.
    for (profile, limit) in [
        (InstrumentPreset::Guitar6, 160),
        (InstrumentPreset::Guitar7, 40),
    ] {
        let result = arrange(&project, profile, &profile.tuning(false))?;
        assert!(result.missing <= limit, "{}: {result:?}", profile.label());
    }
    Ok(())
}

#[test]
fn muted_notes_use_low_strings_and_bends_use_fretted_ones() -> Result {
    for (tab, expected) in [
        ("3:0m 3:0m 3:0m 3:0m", Fingering { string: 2, fret: 5 }),
        ("2:0b 2:0b 2:0b 2:0b", Fingering { string: 3, fret: 4 }),
    ] {
        let (project, _) = build(&six("marks", 120, E8, tab))?;
        let result = arrangement::convert(
            &project.song,
            project.song.tracks[0].id,
            None,
            target(
                InstrumentPreset::Guitar6,
                InstrumentPreset::Guitar6.tuning(false),
            ),
            Mode::PreservePitch,
        )?;
        assert_eq!(result.arrangement.fingerings.len(), 4);
        for position in result.arrangement.fingerings.values() {
            assert_eq!(*position, expected, "{tab}");
        }
    }
    Ok(())
}
