//! Automatic synchronization against recordings with a known answer.
use std::{path::Path, sync::Arc};

use fretforge::{
    audio::bank::{BankSet, Library},
    music::Song,
    project::Project,
    recording::align::{Alignment, Heard, Listener, align},
};

#[allow(dead_code, reason = "The measuring example uses the rest.")]
#[path = "fixtures/uneven.rs"]
mod uneven;
use uneven::{Dice, Played, RATE, band, drifting, play};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn study() -> Result<(Song, Arc<BankSet>), Box<dyn std::error::Error>> {
    let song = Project::load(Path::new("tests/fixtures/switchyard-study.ffsong"))?.song;
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    assert_eq!(warning, "");
    Ok((song, Arc::new(banks)))
}

fn hear(pcm: &[f32], piece: usize) -> Heard {
    let mut listener = Listener::new(RATE);
    pcm.chunks(piece).for_each(|part| listener.push(part));
    listener.finish()
}

/// Distance of every measure from its true start, in milliseconds.
fn misses(found: &Alignment, played: &Played) -> Vec<f64> {
    let measures = found.bars.len() - 1;
    assert_eq!(found.bars.len(), played.bars.len());
    found.bars[..measures]
        .iter()
        .zip(&played.bars)
        .map(|(bar, truth)| ((bar.seconds - truth) * 1000.0).abs())
        .collect()
}

#[test]
fn a_drifting_recording_is_followed_measure_by_measure() -> TestResult {
    let (song, banks) = study()?;
    let mut dice = Dice(5);
    let mut played = play(&drifting(&song, 0.1, &mut dice), &banks, 27);
    played.lead(6.0, &mut dice);
    let found = align(&song, &hear(&played.pcm, 4410))?;
    let misses = misses(&found, &played);
    assert!(misses.iter().all(|ms| *ms < 40.0), "{misses:?}");
    assert_eq!(found.transposition, 0.0);
    assert!(found.bars.iter().all(|bar| !bar.doubtful()));
    assert!(found.bars.is_sorted_by(|a, b| a.seconds < b.seconds));
    Ok(())
}

#[test]
fn a_recording_in_another_key_is_recognized() -> TestResult {
    let (song, banks) = study()?;
    let mut played = play(&song, &banks, 27);
    played.detune(-2.0);
    let found = align(&song, &hear(&played.pcm, 4410))?;
    let misses = misses(&found, &played);
    assert!((found.transposition + 2.0).abs() < 0.4);
    assert!(misses.iter().all(|ms| *ms < 60.0), "{misses:?}");
    Ok(())
}

#[test]
fn a_long_unclear_passage_does_not_lose_the_rest() -> TestResult {
    let (_, banks) = study()?;
    let song = band();
    let bars = song.measures.len();
    let mut dice = Dice(41);
    let mut played = play(&drifting(&song, 0.1, &mut dice), &banks, 27);
    played.bury(bars * 2 / 3, bars - bars / 10, &mut dice);
    let found = align(&song, &hear(&played.pcm, 4410))?;
    let misses = misses(&found, &played);
    assert!(misses.iter().all(|ms| *ms < 250.0), "{misses:?}");
    Ok(())
}

#[test]
fn a_click_goes_on_through_an_unclear_start_and_past_an_early_end() -> TestResult {
    let (_, banks) = study()?;
    let song = band();
    let bars = song.measures.len();
    let mut dice = Dice(43);
    let mut played = play(&song, &banks, 27);
    played.bury(0, 6, &mut dice);
    played.bury(30, 38, &mut dice);
    // The sound stops in the middle of the third measure from the end.
    let end = (played.bars[bars - 3] + played.bars[bars - 2]) / 2.0;
    played.pcm.truncate((end * f64::from(RATE)) as usize);
    let found = align(&song, &hear(&played.pcm, 4410))?;
    let misses = misses(&found, &played);
    assert!(misses.iter().all(|ms| *ms < 25.0), "{misses:?}");
    // The same click before and after the unclear passage leaves no doubt about it.
    assert!(found.bars[30..38].iter().all(|bar| !bar.doubtful()));
    assert!(found.bars[bars - 1].doubtful());
    Ok(())
}

#[test]
fn the_volume_of_the_player_does_not_matter() -> TestResult {
    let (song, banks) = study()?;
    let played = play(&song, &banks, 27);
    let loud = align(&song, &hear(&played.pcm, 4410))?;
    let quiet: Vec<f32> = played.pcm.iter().map(|value| value * 0.03).collect();
    let quiet = align(&song, &hear(&quiet, 4410))?;
    for (loud, quiet) in loud.bars.iter().zip(&quiet.bars) {
        assert!((loud.seconds - quiet.seconds).abs() < 0.011);
    }
    Ok(())
}

#[test]
fn unrelated_sound_is_marked_for_checking() -> TestResult {
    let (song, _) = study()?;
    let mut dice = Dice(9);
    let noise: Vec<f32> = (0..RATE * 60).map(|_| dice.spread(0.3) as f32).collect();
    let found = align(&song, &hear(&noise, 4410))?;
    let doubtful = found.bars.iter().filter(|bar| bar.doubtful()).count();
    assert!(doubtful * 10 >= found.bars.len() * 9, "{doubtful}");
    Ok(())
}

#[test]
fn the_size_of_the_pieces_does_not_matter() -> TestResult {
    let (song, banks) = study()?;
    let mut played = play(&song, &banks, 27);
    played.pcm.truncate(RATE as usize * 8);
    let whole = hear(&played.pcm, played.pcm.len());
    assert!((whole.seconds() - 8.0).abs() < 0.1);
    let small = hear(&played.pcm, 97);
    assert_eq!(align(&song, &whole)?.bars, align(&song, &small)?.bars);
    Ok(())
}

#[test]
fn silence_and_scores_without_notes_are_explained() -> TestResult {
    let (song, banks) = study()?;
    let silent = align(&song, &hear(&vec![0.0; RATE as usize * 5], 4410));
    assert!(silent.unwrap_err().to_string().contains("no sound"));
    let mut played = play(&song, &banks, 27);
    played.pcm.truncate(RATE as usize * 5);
    let empty = align(&Song::blank(), &hear(&played.pcm, 4410));
    assert!(empty.unwrap_err().to_string().contains("no notes"));
    let nothing = align(&song, &Listener::new(RATE).finish());
    assert!(nothing.is_err());
    Ok(())
}
