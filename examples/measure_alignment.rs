//! Measure automatic synchronization on recordings with a known answer.
//!
//! `cargo run --release --example measure_alignment` plays the original studies at a drifting
//! tempo and compares the suggested start of every measure with the true one.
use std::{error::Error, path::Path, sync::Arc, time::Instant};

use fretforge::{
    audio::bank::{BankSet, Library},
    import,
    music::{EventKind, Pitch, Song},
    project::Project,
    recording::align::{Listener, align},
};

#[path = "../tests/fixtures/uneven.rs"]
mod uneven;
use uneven::{Dice, Played, RATE, band, drifting, play};

const CASES: [&str; 13] = [
    "steady",
    "drifting",
    "very quiet",
    "tab 20% slower",
    "3 semitones lower",
    "detuned 40 cents",
    "distorted, noisy",
    "one part in the tab",
    "one note in five wrong",
    "other music first",
    "section played twice",
    "section left out",
    "buried last third",
];

fn case(name: &str, song: &Song, other: &Song, banks: &Arc<BankSet>, seed: u64) -> (Song, Played) {
    let mut dice = Dice(seed);
    let mut tab = song.clone();
    let drift = if name == "steady" { 0.0 } else { 0.1 };
    let mut played = play(&drifting(song, drift, &mut dice), banks, 27);
    let bars = tab.measures.len();
    match name {
        "tab 20% slower" => {
            for tempo in &mut tab.tempos {
                tempo.milli_bpm = tempo.milli_bpm * 4 / 5;
            }
        }
        "3 semitones lower" => played.detune(-3.0),
        "very quiet" => played.pcm.iter_mut().for_each(|v| *v *= 0.03),
        "detuned 40 cents" => played.detune(0.4),
        "distorted, noisy" => played.roughen(&mut dice),
        "one part in the tab" => tab.tracks.truncate(1),
        "one note in five wrong" => {
            // Both ends of a tie keep the same pitch.
            let events = tab.tracks.iter().flat_map(|track| &track.events);
            let tied: Vec<_> = events
                .filter_map(|event| match &event.kind {
                    EventKind::Chord(notes) => Some(notes),
                    EventKind::Rest => None,
                })
                .flatten()
                .filter_map(|note| note.tie_to)
                .collect();
            let events = tab.tracks.iter_mut().flat_map(|track| &mut track.events);
            for event in events {
                if let EventKind::Chord(notes) = &mut event.kind {
                    for note in notes
                        .iter_mut()
                        .filter(|n| n.tie_to.is_none() && !tied.contains(&n.id))
                    {
                        if dice.roll() < 0.2 {
                            note.pitch = Pitch((note.pitch.0 + 1).min(127));
                            note.fingering = None;
                            note.articulations.clear();
                        }
                    }
                }
            }
        }
        "other music first" => {
            let other = play(other, banks, 27);
            let seconds = other.pcm.len() as f64 / f64::from(RATE);
            played.pcm.splice(0..0, other.pcm);
            played.bars.iter_mut().for_each(|bar| *bar += seconds);
        }
        "section played twice" if bars > 20 => played.repeat(bars / 4, bars / 4 + 8),
        "section left out" if bars > 20 => played.cut(bars / 2, bars / 2 + 4),
        "buried last third" => played.bury(bars * 2 / 3, bars - bars / 10, &mut dice),
        _ => {}
    }
    played.lead(1.0 + dice.roll() * 9.0, &mut dice);
    (tab, played)
}

fn main() -> Result<(), Box<dyn Error>> {
    let only = std::env::args().nth(1);
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    if !warning.is_empty() {
        return Err(warning.into());
    }
    let banks = Arc::new(banks);
    let mut songs = vec![("Band piece", band())];
    for (name, path) in [
        ("Copper Switchyard", "assets/copper-switchyard.ffsong"),
        ("Switchyard study", "tests/fixtures/switchyard-study.ffsong"),
    ] {
        songs.push((name, Project::load(Path::new(path))?.song));
    }
    for (name, path) in [
        ("Breakwater", "tests/fixtures/breakwater-gp8.gp"),
        ("Harbor", "tests/fixtures/harbor-gp7.gp"),
    ] {
        let data = import::read_input(Path::new(path))?;
        songs.push((name, import::import(&data, Some(path))?.project.song));
    }
    let others = [songs[1].1.clone(), songs[2].1.clone()];
    println!(
        "{:<18} {:<23} {:>4} {:>7} {:>7} {:>7} {:>6} {:>5} {:>7} {:>6}",
        "song", "case", "bars", "median", "90%", "worst", "<50ms", "check", "missed", "took"
    );
    for (name, song) in &songs {
        for title in CASES {
            if only
                .as_ref()
                .is_some_and(|only| !name.contains(only) && !title.contains(only))
            {
                continue;
            }
            let (tab, played) = case(
                title,
                song,
                &others[usize::from(*name == "Copper Switchyard")],
                &banks,
                41,
            );
            let started = Instant::now();
            let mut listener = Listener::new(RATE);
            for part in played.pcm.chunks(4410) {
                listener.push(part);
            }
            let heard = listener.finish();
            let listened = started.elapsed().as_secs_f32();
            let found = match align(&tab, &heard) {
                Ok(found) => found,
                Err(error) => {
                    println!("{name:<18} {title:<23} {error}");
                    continue;
                }
            };
            let matched = started.elapsed().as_secs_f32() - listened;
            // The end of the score has no struck note of its own.
            let bars = &found.bars[..found.bars.len() - 1];
            let away: Vec<f64> = bars
                .iter()
                .zip(&played.bars)
                .map(|(bar, truth)| (bar.seconds - truth) * 1000.0)
                .collect();
            let mut sizes: Vec<f64> = away
                .iter()
                .map(|ms| ms.abs())
                .filter(|ms| ms.is_finite())
                .collect();
            sizes.sort_by(f64::total_cmp);
            let part = |share: f64| sizes[((sizes.len() - 1) as f64 * share) as usize];
            let near = sizes.iter().filter(|ms| **ms < 50.0).count();
            let doubtful = bars.iter().filter(|bar| bar.doubtful()).count();
            // Wrong, but not marked for checking.
            let missed = bars
                .iter()
                .zip(&away)
                .filter(|(bar, ms)| ms.abs() >= 100.0 && !bar.doubtful())
                .count();
            println!(
                "{name:<18} {title:<23} {:>4} {:>5.0}ms {:>5.0}ms {:>5.0}ms {:>5.0}% {doubtful:>5} {missed:>7} {listened:>2.1}+{matched:.1}s {:+.1}",
                bars.len(),
                part(0.5),
                part(0.9),
                part(1.0),
                near as f64 / sizes.len() as f64 * 100.0,
                found.transposition,
            );
            if std::env::var_os("BARS").is_some() {
                for (bar, ms) in bars.iter().zip(&away) {
                    print!("{}:{ms:.0}/{:.2} ", bar.occurrence + 1, bar.confidence);
                }
                println!();
            }
        }
    }
    Ok(())
}
